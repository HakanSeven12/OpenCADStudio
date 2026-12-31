use super::*;

mod text_tools;
mod zoom;

/// XPLODE's property overrides: the properties stamped on every object the
/// exploded references become.
#[derive(Default, Clone, Debug)]
struct XplodeOverrides {
    color: Option<document::types::Color>,
    layer: Option<String>,
    linetype: Option<String>,
    line_weight: Option<document::types::LineWeight>,
}

impl XplodeOverrides {
    /// Parse `COLOR <value> LAYER <name> LINETYPE <name> LINEWEIGHT <mm>` in
    /// any order. Keywords are case-insensitive; a keyword without a value, or
    /// a value the drawing cannot represent, is an error.
    fn parse(rest: &str) -> Result<Self, String> {
        let tokens: Vec<&str> = rest.split_whitespace().collect();
        let mut overrides = Self::default();
        let mut index = 0;
        while index < tokens.len() {
            let key = tokens[index].to_ascii_uppercase();
            let Some(value) = tokens.get(index + 1) else {
                return Err(crate::tf!("XPLODE: {key} needs a value.").to_string());
            };
            match key.as_str() {
                "COLOR" | "COLOUR" | "C" => {
                    overrides.color = Some(
                        crate::ui::window::attman_dialog::parse_color(value).ok_or_else(|| {
                            crate::tf!("XPLODE: \"{value}\" is not a colour.").to_string()
                        })?,
                    );
                }
                "LAYER" | "LA" => overrides.layer = Some(value.to_string()),
                "LINETYPE" | "LT" => overrides.linetype = Some(value.to_string()),
                "LINEWEIGHT" | "LW" => {
                    overrides.line_weight = Some(
                        crate::ui::window::attman_dialog::parse_lineweight(value).ok_or_else(
                            || crate::tf!("XPLODE: \"{value}\" is not a lineweight.").to_string(),
                        )?,
                    );
                }
                other => {
                    return Err(crate::tf!(
                        "XPLODE: unknown property \"{other}\" (COLOR, LAYER, LINETYPE, LINEWEIGHT)."
                    )
                    .to_string());
                }
            }
            index += 2;
        }
        Ok(overrides)
    }
}

/// Stamp the requested overrides onto one exploded object.
fn apply_xplode_overrides(piece: &mut document::EntityType, overrides: &XplodeOverrides) {
    let common = piece.common_mut();
    if let Some(color) = overrides.color {
        common.color = color;
        common.color_name = None;
    }
    if let Some(layer) = &overrides.layer {
        common.layer = layer.clone();
    }
    if let Some(linetype) = &overrides.linetype {
        common.linetype = linetype.clone();
    }
    if let Some(line_weight) = overrides.line_weight {
        common.line_weight = line_weight;
    }
}

fn selected_edge_body(app: &OpenCADStudio, tab: usize) -> Option<document::Handle> {
    let scene = &app.tabs.get(tab)?.scene;
    let selected = scene.selected_handles_in_order();
    let [handle] = selected.as_slice() else {
        return None;
    };

    if matches!(
        scene.session.document.get_entity(*handle),
        Some(document::EntityType::Solid3D(_) | document::EntityType::Surface(_))
    ) {
        Some(*handle)
    } else {
        None
    }
}

/// The edges of `target` picked with Ctrl+click go into an edge command that
/// starts, as if picked at its prompt.
fn preselect_edges(
    app: &OpenCADStudio,
    tab: usize,
    target: Option<document::Handle>,
    command: &mut crate::modules::model::edge_cmd::SolidEdgeCommand,
) {
    let Some((handle, parts)) =
        target.and_then(|handle| Some((handle, app.tabs[tab].scene.session.picked_parts(handle)?)))
    else {
        return;
    };
    for (_, at) in parts.iter().filter(|(part, _)| **part & crate::scene::SUB_PART_EDGE != 0) {
        crate::command::CadCommand::on_entity_pick(command, handle, glam::DVec3::from_array(*at));
    }
}

fn solid_edge_sources(
    app: &mut OpenCADStudio,
    tab: usize,
) -> Vec<(document::Handle, ocs_solid::model::Brep)> {
    let handles = app.tabs[tab]
        .scene
        .session.document
        .entities()
        .filter_map(|entity| {
            matches!(
                entity,
                document::EntityType::Solid3D(_) | document::EntityType::Surface(_)
            )
            .then_some(entity.common().handle)
        })
        .collect::<Vec<_>>();
    app.tabs[tab].scene.restore_solid_models(&handles);
    handles
        .into_iter()
        .filter_map(|handle| {
            app.tabs[tab]
                .scene
                .models.solid_models
                .get(&handle)
                .cloned()
                .map(|body| (handle, body))
        })
        .collect()
}

impl OpenCADStudio {

    /// EXPLODE and BURST: break the selection into simple entities. BURST
    /// keeps a block reference's attribute values as text.
    fn explode_selection(&mut self, i: usize, keep_attributes: bool) {
        use crate::modules::draw::modify::explode::{
            apply_explode_replacements, plan_burst, plan_explode_in_context,
        };
        let selected: Vec<_> = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .filter(|(handle, _)| {
                !self.tabs[i].scene.is_layer_locked(*handle)
                    && !self.tabs[i].scene.native_edit_disabled(*handle)
            })
            .collect();
        if selected.is_empty() {
            use crate::modules::draw::select::SelectObjectsCommand;
            let cmd = SelectObjectsCommand::new(if keep_attributes { "BURST" } else { "EXPLODE" });
            self.command_line.push_info(&cmd.prompt());
            self.tabs[i].active_cmd = Some(Box::new(cmd));
            return;
        }
        // EXPLMODE 0 keeps references that are not uniformly and positively
        // scaled whole.
        let selected: Vec<_> = if super::blockvars::explmode(&self.tabs[i].scene.session.document) == 0 {
            selected
                .into_iter()
                .filter(|(_, entity)| match entity {
                    document::EntityType::Insert(ins) => {
                        let (x, y, z) = (ins.x_scale(), ins.y_scale(), ins.z_scale());
                        let uniform = x > 0.0 && (x - y).abs() <= 1e-10 && (x - z).abs() <= 1e-10;
                        if !uniform {
                            self.command_line
                                .push_output("The object is not uniformly and positively scaled.");
                        }
                        uniform
                    }
                    _ => true,
                })
                .collect()
        } else {
            selected
        };
        let replacements = if keep_attributes {
            plan_burst(&selected, &self.tabs[i].scene.session.document)
        } else {
            // Each object explodes as it is drawn: one on the sheet as the
            // scale the sheet stores shows it, whatever viewport is picked
            // with it.
            let scene = &self.tabs[i].scene;
            let drawn_scale = scene.drawn_annotation_scales();
            selected
                .iter()
                .flat_map(|entry| {
                    plan_explode_in_context(
                        std::slice::from_ref(entry),
                        &scene.session.document,
                        drawn_scale(entry.0),
                    )
                })
                .collect::<Vec<_>>()
        };
        let exploded = replacements.len();
        if exploded > 0 {
            self.push_undo_snapshot(i, if keep_attributes { "BURST" } else { "EXPLODE" });
        }
        apply_explode_replacements(&mut self.tabs[i].scene, replacements);
        if exploded > 0 {
            self.tabs[i].dirty = true;
            self.refresh_properties();
            self.command_line.push_output(
                crate::tf!(
                    "{exploded} object(s) {}.",
                    if keep_attributes { "burst" } else { "exploded" }
                )
                .as_ref(),
            );
        } else if keep_attributes {
            self.command_line
                .push_info(crate::t!("BURST: no explodable objects selected.").as_ref());
        } else {
            self.command_line
                .push_info(crate::t!("EXPLODE: no explodable objects selected.").as_ref());
        }
    }

    /// XPLODE: explode the selection, then stamp the named properties on
    /// every object that came out of it.
    fn xplode_selection(&mut self, i: usize, overrides: &XplodeOverrides) {
        let selected: Vec<_> = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .filter(|(handle, _)| !self.tabs[i].scene.is_layer_locked(*handle))
            .collect();
        if selected.is_empty() {
            use crate::modules::draw::select::SelectObjectsCommand;
            let cmd = SelectObjectsCommand::new("XPLODE");
            self.command_line.push_info(&cmd.prompt());
            self.tabs[i].active_cmd = Some(Box::new(cmd));
            return;
        }

        // A layer name is resolved to the layer's own spelling; a name no
        // layer has is refused rather than written to the pieces.
        let mut overrides = overrides.clone();
        if let Some(name) = &overrides.layer {
            let Some(layer) = self.tabs[i]
                .scene
                .session.document
                .layers
                .iter()
                .find(|layer| layer.name.eq_ignore_ascii_case(name))
            else {
                self.command_line
                    .push_error(crate::tf!("XPLODE: no layer named \"{name}\".").as_ref());
                return;
            };
            overrides.layer = Some(layer.name.clone());
        }

        use crate::modules::draw::modify::explode::plan_explode_in_context;
        // Each object explodes as it is drawn, as in `explode_selection`.
        let mut replacements: Vec<_> = {
            let scene = &self.tabs[i].scene;
            let drawn_scale = scene.drawn_annotation_scales();
            selected
                .iter()
                .flat_map(|entry| {
                    plan_explode_in_context(
                        std::slice::from_ref(entry),
                        &scene.session.document,
                        drawn_scale(entry.0),
                    )
                })
                .collect()
        };
        for (_, pieces) in &mut replacements {
            for piece in pieces {
                apply_xplode_overrides(piece, &overrides);
            }
        }
        let exploded = replacements.len();
        if exploded > 0 {
            self.push_undo_snapshot(i, "XPLODE");
        }
        crate::modules::draw::modify::explode::apply_explode_replacements(
            &mut self.tabs[i].scene,
            replacements,
        );
        if exploded > 0 {
            self.tabs[i].dirty = true;
            self.refresh_properties();
            self.command_line.push_output(
                crate::tf!("{exploded} object(s) exploded with new properties.").as_ref(),
            );
        } else {
            self.command_line
                .push_info(crate::t!("XPLODE: no explodable objects selected.").as_ref());
        }
    }

    /// The selected dimensions that are not on a locked layer.
    fn selected_editable_dimensions(&self, i: usize) -> Vec<document::Handle> {
        let scene = &self.tabs[i].scene;
        scene
            .selected_entities()
            .into_iter()
            .filter(|(handle, entity)| {
                matches!(entity, document::EntityType::Dimension(_))
                    && !scene.is_layer_locked(*handle)
            })
            .map(|(handle, _)| handle)
            .collect()
    }
}

fn start_dimjogged(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::annotate::jogged_radius_dim::JoggedRadiusDimensionCommand;
    let defaults = crate::scene::creation_style::current_dimension_defaults(
        &app.tabs[i].scene.session.document,
    );
    let new_cmd = JoggedRadiusDimensionCommand::new(defaults);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DIMJOGGED", "DIMJOG"],
    start_dimjogged
));

/// LEADER draws a leader line with an annotation; QLEADER is the same
/// quick leader-plus-annotation operation.
fn start_leader(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::annotate::leader_cmd::LeaderCommand;
    let defaults = crate::scene::creation_style::current_dimension_defaults(
        &app.tabs[i].scene.session.document,
    );
    let multiplier = app.tabs[i].scene.creation_annotation_multiplier();
    let new_cmd = LeaderCommand::with_defaults(defaults, multiplier);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LEADER", "QLEADER"],
    start_leader
));

/// MLEADER with the current style, scale and layer of tab `i`.
pub(super) fn mleader_command(
    app: &OpenCADStudio,
    i: usize,
) -> crate::modules::annotate::mleader_cmd::MLeaderCommand {
    use crate::modules::annotate::mleader_cmd::MLeaderCommand;
    let name = app.tabs[i]
        .scene
        .session.document
        .header
        .current_mleader_style_name
        .clone();
    let style =
        app.tabs[i]
            .scene
            .session.document
            .objects
            .iter()
            .find_map(|(handle, object)| match object {
                document::objects::ObjectType::MultiLeaderStyle(style)
                    if style.name.eq_ignore_ascii_case(&name) =>
                {
                    let mut style = style.clone();
                    style.handle = *handle;
                    Some(style)
                }
                _ => None,
            });
    let multiplier = app.tabs[i].scene.creation_annotation_multiplier();
    let block_sources = app.tabs[i]
        .scene
        .session.document
        .block_records
        .iter()
        .filter(|block| !block.name.is_empty() && !block.name.starts_with('*'))
        .map(|block| (block.name.clone(), block.handle))
        .collect();
    let layers = app.tabs[i]
        .scene
        .session.document
        .layers
        .iter()
        .map(|layer| layer.name.clone())
        .collect();
    let text_styles = app.tabs[i]
        .scene
        .session.document
        .text_styles
        .iter()
        .map(|style| (style.name.clone(), style.handle))
        .collect();
    style
        .map_or_else(MLeaderCommand::new, |style| {
            MLeaderCommand::with_style(*(style), multiplier)
        })
        .with_drawing_resources(block_sources, layers, text_styles)
        .with_layer(app.layer_variable(i, "MLEADERLAYER"))
}

fn start_mleader(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let new_cmd = mleader_command(app, i);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MLEADER"],
    start_mleader
));

fn start_tolerance(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_tolerance_dialog(None);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TOLERANCE"],
    start_tolerance
));

/// The text height and style the mechanical symbols are drawn with: the
/// current dimension style's, scaled as its dimensions are.
pub(super) fn symbol_text(app: &OpenCADStudio, i: usize) -> (f64, String) {
    let scene = &app.tabs[i].scene;
    let defaults = crate::scene::creation_style::current_dimension_defaults(&scene.session.document);
    let scale = if defaults.annotative {
        scene.creation_annotation_multiplier()
    } else {
        defaults.scale
    };
    (defaults.text_height * scale, defaults.text_style_name)
}

fn start_symbol(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CadCommand;
    use crate::modules::annotate::{surface_symbol::SurfaceSymbolCommand, weld_symbol::WeldSymbolCommand};
    let (h, style) = symbol_text(app, i);
    let mut command: Box<dyn CadCommand> = if command_text.eq_ignore_ascii_case("WELDSYM") {
        Box::new(WeldSymbolCommand::new(h, style))
    } else {
        Box::new(SurfaceSymbolCommand::new(h, style))
    };
    let plane = if app.tabs[i].editing_model_space() {
        app.tabs[i].ucs_xform().working_plane()
    } else {
        crate::command::WorkingPlane::default()
    };
    command.set_working_plane(plane);
    app.command_line.push_info(&command.prompt());
    app.command_line.set_step_options(command.options());
    app.tabs[i].active_cmd = Some(command);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SURFSYM", "WELDSYM"],
    start_symbol
));

fn start_table(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.start_command_line_table();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["-TABLE"],
    start_table
));

fn start_tabledit(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    app.table_edit_ui.table_edit_command_line = cmd == "-TABLEDIT" || app.script_answers();
    use crate::modules::annotate::table_cmd::TableditCommand;
    let cmd = TableditCommand::new();
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TABLEDIT", "-TABLEDIT"],
    start_tabledit
));

fn start_dimcontinue(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = app.dim_continue_command(i, false);
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DIMCONTINUE"],
    start_dimcontinue
));

fn start_dimbaseline(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = app.dim_baseline_command(i, false);
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DIMBASELINE"],
    start_dimbaseline
));

fn start_qdim(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::annotate::qdim::QdimCommand;
    // Spaced like DIMBASELINE: by the drawing's DIMDLI.
    let dim_spacing = app.current_dimdli(i);
    let selection = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(handle, entity)| crate::command::SelectionEntity {
            handle,
            entity: entity.clone(),
            surface_area: None,
        })
        .collect();
    let cmd =
        QdimCommand::new(selection, dim_spacing, app.prefs.quick_dimension_snap_priority);
    let priority = if app.prefs.quick_dimension_snap_priority == 1 {
        crate::t!("Associative dimension priority = Intersection")
    } else {
        crate::t!("Associative dimension priority = Endpoint")
    };
    app.command_line.push_output(&priority);
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["QDIM"],
    start_qdim
));

fn start_plotwindow(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::view::plot_window::PlotWindowCommand;
    let mut cmd = PlotWindowCommand::new();
    cmd.right = app.model_plot_view().right();
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PLOTWINDOW"],
    start_plotwindow
));

fn start_dview(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::view::dview::DviewCommand;
    let twist = {
        let scene = &app.tabs[i].scene;
        let roll = match scene.session.active_viewport {
            Some(_) => scene.navigation_camera().roll(),
            None => scene.view_state.camera.borrow().roll(),
        };
        -(roll as f64)
    };
    let cmd = DviewCommand::new(twist.rem_euclid(std::f64::consts::TAU));
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DVIEW"],
    start_dview
));

fn start_stretch(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    // With a prior selection the command goes directly to the base point
    // prompt, as it should behave. If selected by a crossing window, only
    // vertices within that window stretch (wholly enclosed objects move).
    // If selected without a crossing window (e.g. clicked or normal window),
    // the preselected objects move rigidly.
    // With no selection, the crossing window itself selects the objects (#338).
    use crate::modules::draw::modify::stretch::StretchCommand;
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .filter(|h| !app.tabs[i].scene.is_layer_locked(*h))
        .collect();
    let wires = if handles.is_empty() {
        Vec::new()
    } else {
        app.tabs[i].scene.wire_models_for(&handles)
    };

    let new_cmd = if handles.is_empty() {
        StretchCommand::new(handles, wires)
    } else {
        // Index the one tessellation by handle instead of asking the scene
        // for each handle again (and again for outsiders). An entity can
        // tessellate into several wires, so keep them all: the old per-handle
        // loop tested and boxed every one.
        let mut aabb_by_handle: std::collections::HashMap<document::Handle, Vec<[f64; 4]>> =
            std::collections::HashMap::new();
        for wire in &wires {
            let Some(handle) = crate::scene::Scene::handle_from_wire_name(&wire.name) else {
                continue;
            };
            aabb_by_handle
                .entry(handle)
                .or_default()
                .push(wire.aabb.map(f64::from));
        }

        let mut windows = Vec::new();
        if let Some((lo, hi)) = app.tabs[i].last_crossing_window {
            let min_x = lo[0].min(hi[0]);
            let min_y = lo[1].min(hi[1]);
            let max_x = lo[0].max(hi[0]);
            let max_y = lo[1].max(hi[1]);
            // StretchArea stores plane-local XY only; use a finite Z
            // so the box is accepted (non-finite corners are rejected).
            let win_min = glam::DVec3::new(min_x, min_y, 0.0);
            let win_max = glam::DVec3::new(max_x, max_y, 0.0);

            let overlaps = |[x0, y0, x1, y1]: [f64; 4]| {
                x0 <= max_x && x1 >= min_x && y0 <= max_y && y1 >= min_y
            };
            let touches = |h: document::Handle| {
                // A rounded display box can miss a small crossing window by
                // centimetres. Check the model before inferring a whole pick.
                aabb_by_handle
                    .get(&h)
                    .is_some_and(|boxes| boxes.iter().copied().any(overlaps))
                    || app.tabs[i]
                        .scene
                        .session
                        .document
                        .get_entity(h)
                        .and_then(crate::scene::entity_world_aabb_f64)
                        .is_some_and(overlaps)
            };

            if handles.iter().any(|h| touches(*h)) {
                windows.push((win_min, win_max));
                // Any handle that does not touch the crossing window was selected
                // outside it (e.g. individually picked), so it moves as a whole.
                for h in &handles {
                    if touches(*h) {
                        continue;
                    }
                    let Some(boxes) = aabb_by_handle.get(h) else {
                        continue;
                    };
                    for [x0, y0, x1, y1] in boxes {
                        if [x0, y0, x1, y1].iter().all(|v| v.is_finite()) {
                            windows.push((
                                glam::DVec3::new(x0 - 1e-4, y0 - 1e-4, 0.0),
                                glam::DVec3::new(x1 + 1e-4, y1 + 1e-4, 0.0),
                            ));
                        }
                    }
                }
            }
        }
        StretchCommand::preselected_with_windows(handles, wires, windows)
    };
    app.command_line.push_info(&new_cmd.prompt());
    app.command_line.set_step_options(new_cmd.options());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    app.push_ucs_to_cmd(i);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["STRETCH"],
    start_stretch
));

fn start_filletedge(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::model::edge_cmd::{EdgeOperation, SolidEdgeCommand};
    let target = selected_edge_body(app, i);
    let bodies = solid_edge_sources(app, i);
    let mut command = SolidEdgeCommand::new(
        EdgeOperation::Fillet,
        target,
        bodies,
        crate::scene::WireModel::SELECTED,
    );
    preselect_edges(app, i, target, &mut command);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FILLETEDGE", "SOLIDFILLET"],
    start_filletedge
));

fn start_blend(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::modify::blend::BlendCommand;
    let all_entities: Vec<_> = app.tabs[i]
        .scene
        .visible_entities_for_edit(|_| true)
        .into_iter()
        .map(|(_, e)| e)
        .collect();
    let new_cmd = BlendCommand::new(all_entities);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BLEND", "BLE"],
    start_blend
));

fn start_array(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("ARRAYRECT");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::array::ArrayRectCommand;
        let wires = app.tabs[i].scene.wire_models_for(&handles);
        let new_cmd = ArrayRectCommand::new(handles, wires);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ARRAYRECT"],
    start_array
));

/// ARRAY: the objects, then the type, then the command for that type.
fn start_array_type(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let command: Box<dyn crate::command::CadCommand> = if app.tabs[i].scene.selected_entities().is_empty() {
        Box::new(crate::modules::draw::select::SelectObjectsCommand::new("ARRAY"))
    } else {
        Box::new(
            crate::command::KeywordCommand::new(
                "ARRAY",
                "ARRAY  Enter array type [Rectangular/PAth/POlar] <Rectangular>:",
                vec![
                    ("Rectangular", "RECTANGULAR", None),
                    ("PAth", "PATH", None),
                    ("POlar", "POLAR", None),
                ],
            )
            .with_default("RECTANGULAR"),
        )
    };
    app.command_line.push_info(&command.prompt());
    app.command_line.set_step_options(command.options());
    app.tabs[i].active_cmd = Some(command);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["ARRAY"], start_array_type));

/// `ARRAY <type>`: straight to the command for that type.
fn start_array_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let word = command_text.split_whitespace().nth(1)?;
    let command = [("PATH", "ARRAYPATH"), ("POLAR", "ARRAYPOLAR"), ("RECTANGULAR", "ARRAYRECT")]
        .into_iter()
        .find(|(kind, _)| kind.starts_with(word))
        .map(|(_, command)| command)?;
    Some(app.dispatch_command(command))
}

inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: "ARRAY ", start: start_array_args });

/// ARRAYCLASSIC: the Array window for the selected objects (#4937).
fn start_arrayclassic(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("ARRAYCLASSIC");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
        return Some(app.finish_dispatch(command_text));
    }
    let (mut min, mut max) = (glam::DVec2::splat(f64::INFINITY), glam::DVec2::splat(f64::NEG_INFINITY));
    for wire in app.tabs[i].scene.wire_models_for(&handles) {
        let [x0, y0, x1, y1] = wire.aabb.map(f64::from);
        if [x0, y0, x1, y1].iter().all(|v| v.is_finite() && v.abs() < 1e15) {
            min = min.min(glam::DVec2::new(x0, y0));
            max = max.max(glam::DVec2::new(x1, y1));
        }
    }
    let (size, middle) = if min.x <= max.x {
        (max - min, (min + max) * 0.5)
    } else {
        (glam::DVec2::ZERO, glam::DVec2::ZERO)
    };
    let (row, column) = crate::modules::draw::modify::array::default_rect_spacing(size.x, size.y);
    app.dialogs.array_classic = Some(crate::ui::window::array_classic::State::new(
        handles,
        [middle.x, middle.y],
        row,
        column,
    ));
    app.active_modal = Some(crate::app::ModalKind::ArrayClassic);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ARRAYCLASSIC"],
    start_arrayclassic
));

fn start_arraypolar(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("ARRAYPOLAR");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::array::ArrayPolarCommand;
        let wires = app.tabs[i].scene.wire_models_for(&handles);
        let new_cmd = ArrayPolarCommand::new(handles, wires);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ARRAYPOLAR"],
    start_arraypolar
));

fn start_arraypath(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("ARRAYPATH");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::array::ArrayPathCommand;
        let wires = app.tabs[i].scene.wire_models_for(&handles);
        let all_entities: Vec<_> = app.tabs[i]
            .scene
            .visible_entities_for_edit(|_| true)
            .into_iter()
            .map(|(_, e)| e)
            .collect();
        let new_cmd = ArrayPathCommand::new(handles, wires, all_entities);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ARRAYPATH"],
    start_arraypath
));

fn start_array3d(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("ARRAY3D");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::array::Array3DCommand;
        let new_cmd = Array3DCommand::new(handles);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ARRAY3D", "3DARRAY"],
    start_array3d
));

fn start_chamferedge(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::model::edge_cmd::SolidEdgeCommand;
    let target = selected_edge_body(app, i);
    let header = &app.tabs[i].scene.session.document.header;
    let distances = (header.chamfer_distance_a, header.chamfer_distance_b);
    let bodies = solid_edge_sources(app, i);
    let mut command = SolidEdgeCommand::new_chamfer(
        target,
        bodies,
        crate::scene::WireModel::SELECTED,
        distances,
    );
    preselect_edges(app, i, target, &mut command);
    let distances = command.chamfer_distances();
    app.command_line.push_output(
        crate::tf!(
            "Distance1 = {:.4}, Distance2 = {:.4}",
            distances.0,
            distances.1
        )
        .as_ref(),
    );
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CHAMFEREDGE", "SOLIDCHAMFER"],
    start_chamferedge
));

fn start_explode(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    app.explode_selection(i, cmd == "BURST");
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["EXPLODE", "BURST"],
    start_explode
));

fn start_offset(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::modify::offset::{is_offsettable, OffsetCommand};
    let all_entities: Vec<_> = app.tabs[i]
        .scene
        .visible_entities_for_edit(|_| true)
        .into_iter()
        .map(|(_, e)| e)
        .collect();
    // Pick-first (#422): with offsettable objects already selected,
    // skip the distance and pick steps and open on the live side
    // preview.
    let preselected: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(_, e)| e.clone())
        .filter(is_offsettable)
        .collect();
    let new_cmd = if preselected.is_empty() {
        OffsetCommand::new(all_entities)
    } else {
        OffsetCommand::with_selection(all_entities, preselected)
    };
    app.command_line
        .push_info(&crate::modules::draw::modify::offset::current_settings_line());
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["OFFSET"],
    start_offset
));

fn start_extrim(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::modify::trim::{is_trim_boundary_entity, ExtrimCommand};
    let all = app.tabs[i]
        .scene
        .visible_entities_for_edit(is_trim_boundary_entity);
    let new_cmd = ExtrimCommand::new(all);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["EXTRIM"],
    start_extrim
));

fn start_extend(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::modify::trim::{is_trim_boundary_entity, ExtendCommand};
    // A linear or aligned dimension is extended but never bounds (#3434).
    let entities = app.tabs[i].scene.visible_entities_for_edit(|entity| {
        is_trim_boundary_entity(entity) || matches!(entity, document::EntityType::Dimension(_))
    });
    let initial_edges: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .filter(|(_, entity)| {
            is_trim_boundary_entity(entity)
                || matches!(entity, document::EntityType::Insert(_))
        })
        .map(|(handle, _)| handle)
        .collect();
    let frame = trim_projection_frame(app, i);
    let all_entities = frame.entities_in(entities.into_iter().map(|(_, e)| e).collect());
    let block_boundaries = trim_block_boundaries(app, i)
        .into_iter()
        .map(|(handle, entities)| (handle, frame.entities_in(entities)))
        .collect();
    let mut new_cmd =
        ExtendCommand::with_block_boundaries(all_entities, block_boundaries, initial_edges);
    new_cmd.frame = frame;
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["EXTEND"],
    start_extend
));

fn start_dimoverride(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::annotate::dimoverride::DimOverrideCommand;
    let document = &app.tabs[i].scene.session.document;
    let style = document
        .dim_styles
        .iter()
        .find(|style| {
            style
                .name
                .eq_ignore_ascii_case(&document.header.current_dimstyle_name)
        })
        .cloned();
    let named = crate::modules::annotate::dimoverride::NamedValues {
        defaults: style
            .as_ref()
            .map(|style| {
                let block = |handle: document::Handle| {
                    document
                        .block_records
                        .iter()
                        .find(|record| !handle.is_null() && record.handle == handle)
                        .map_or_else(
                            || "ClosedFilled".to_string(),
                            |record| record.name.clone(),
                        )
                };
                vec![
                    ("DIMBLK".to_string(), block(style.dimblk)),
                    ("DIMBLK1".to_string(), block(style.dimblk1)),
                    ("DIMBLK2".to_string(), block(style.dimblk2)),
                    ("DIMLDRBLK".to_string(), block(style.dimldrblk)),
                    ("DIMTXSTY".to_string(), style.dimtxsty.clone()),
                ]
            })
            .unwrap_or_default(),
        blocks: document
            .block_records
            .iter()
            .map(|record| record.name.clone())
            .collect(),
        text_styles: document
            .text_styles
            .iter()
            .filter(|style| !style.is_shape_file && !style.name.is_empty())
            .map(|style| style.name.clone())
            .collect(),
    };
    let cmd = DimOverrideCommand::new(style, named);
    app.command_line.push_info(&cmd.prompt());
    app.command_line.set_step_options(cmd.options());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DIMOVERRIDE"],
    start_dimoverride
));

/// DIMREASSOCIATE's Disassociated: every dimension of the space
/// without associations.
fn start_dimreassociate_disassociated(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let scene = &app.tabs[i].scene;
    let handles: Vec<document::Handle> = scene
        .session.document
        .entities()
        .filter_map(|entity| match entity {
            document::EntityType::Dimension(dimension) => {
                Some(dimension.base().common.handle)
            }
            _ => None,
        })
        .filter(|&handle| {
            scene.session.document.get_entity(handle).is_some_and(|entity| {
                entity.common().owner_handle == scene.current_layout_block_handle_pub()
            }) && scene.session.dimension_association(handle).is_none()
                && !scene.is_layer_locked(handle)
        })
        .collect();
    app.tabs[i].scene.session.deselect_all();
    if handles.is_empty() {
        return Some(app.finish_dispatch(cmd));
    }
    let found = handles.len();
    app.command_line.push_output(&crate::tf!("{found} found"));
    app.tabs[i].scene.select_entities(&handles);
    Some(app.dispatch_command("DIMREASSOCIATE"))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_DIMREASSOCIATE_DISASSOCIATED"],
    start_dimreassociate_disassociated
));

/// DIMREGEN: solve every association against the current geometry,
/// drop each generated picture, and report what could not be solved.
fn start_dimregen(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::scene::ChangeKind;
    let (refreshed, broken, pictures, total, associated) = {
        let scene = &mut app.tabs[i].scene;
        let dimensions: Vec<document::Handle> = scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Dimension(dimension) => {
                    Some(dimension.base().common.handle)
                }
                _ => None,
            })
            .collect();
        let associated: Vec<document::Handle> = dimensions
            .iter()
            .copied()
            .filter(|handle| scene.session.dimension_association(*handle).is_some())
            .collect();
        // Every entity counts as changed: DIMREGEN is the explicit
        // "solve the associations again" pass. Entities live in
        // their own table, not in `objects` (which holds the
        // association records themselves), so walking objects
        // would never match a source handle.
        let changes: Vec<(document::Handle, ChangeKind)> = scene
            .session.document
            .entities()
            .map(|entity| (entity.common().handle, ChangeKind::Modified))
            .collect();
        let refreshed = scene.refresh_associative_dimensions(&changes);
        let mut broken = Vec::new();
        for handle in &associated {
            let status = scene.dimension_association_status(*handle);
            if status.iter().any(|(_, state)| {
                !matches!(state, crate::scene::ReferenceStatus::Resolved)
            }) {
                broken.push(*handle);
            }
        }
        // Pictures saved with a dimension bypass generated
        // rendering, so they are dropped after a resolved solve.
        let pictures: Vec<document::Handle> = scene
            .session.document
            .entities()
            .filter(|entity| {
                matches!(entity, document::EntityType::Dimension(d)
                    if !d.base().block_name.is_empty())
            })
            .map(|entity| entity.common().handle)
            .collect();
        (
            refreshed,
            broken,
            pictures,
            dimensions.len(),
            associated.len(),
        )
    };
    if !refreshed.is_empty() || !pictures.is_empty() {
        app.push_undo_snapshot(i, "DIMREGEN");
        for &handle in &pictures {
            app.tabs[i].scene.invalidate_dim_block_recorded(handle);
        }
        app.tabs[i].scene.bump_entities(&refreshed);
        app.tabs[i].dirty = true;
    }
    app.command_line.push_output(
        crate::tf!(
            "DIMREGEN: {} updated, {} broken, {} without association.",
            refreshed.len(),
            broken.len(),
            total.saturating_sub(associated)
        )
        .as_ref(),
    );
    for handle in broken {
        app.command_line.push_output(
            crate::tf!(
                "  Dimension {:X} has a reference that no longer resolves.",
                handle.value()
            )
            .as_ref(),
        );
    }
    app.refresh_properties();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DIMREGEN"],
    start_dimregen
));

fn start_table_link_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    app.place_command_line_link_table(&cmd["-TABLE _LINK ".len()..]);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-TABLE _LINK ",
    start: start_table_link_args,
});

fn start_xplode_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    match XplodeOverrides::parse(&cmd["XPLODE ".len()..]) {
        Ok(overrides) => app.xplode_selection(i, &overrides),
        Err(message) => app.command_line.push_error(&message),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "XPLODE ",
    start: start_xplode_args,
});

fn start_dimoverride_apply_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let spec = cmd.trim_start_matches("DIMOVERRIDE_APPLY ").trim();
    // Arrowhead blocks and the text style are written as handles,
    // resolved (a standard arrowhead's block made) once here.
    use crate::modules::annotate::dimoverride::NAMED_VALUE_VARS;
    let mut handle_values = Vec::new();
    let spec: String = spec
        .split(';')
        .filter(|entry| {
            let (name, value) = entry.split_once('=').unwrap_or((entry, ""));
            let name = name.trim().to_ascii_uppercase();
            if !NAMED_VALUE_VARS.contains(&name.as_str()) {
                return true;
            }
            handle_values.push((name, value.trim().to_string()));
            false
        })
        .collect::<Vec<_>>()
        .join(";");
    let spec = spec.as_str();
    let mut resolved_handles = Vec::new();
    for (name, value) in handle_values {
        use crate::entities::dim_override as dov;
        let doc = &mut app.tabs[i].scene.session.document;
        let (code, handle) = if name == "DIMTXSTY" {
            let found = doc
                .text_styles
                .iter()
                .find(|style| style.name.eq_ignore_ascii_case(&value))
                .map(|style| style.handle);
            (dov::DIMTXSTY, found)
        } else {
            let code = match name.as_str() {
                "DIMBLK" => dov::DIMBLK,
                "DIMBLK1" => dov::DIMBLK1,
                "DIMBLK2" => dov::DIMBLK2,
                _ => dov::DIMLDRBLK,
            };
            let block = crate::entities::arrowheads::typed_standard_block(&value)
                .map(str::to_string)
                .unwrap_or(value.clone());
            (code, crate::entities::arrowheads::resolve(doc, &block))
        };
        if let Some(handle) = handle {
            resolved_handles.push((code, document::xdata::XDataValue::Handle(handle)));
        }
    }
    let values = if spec.eq_ignore_ascii_case("CLEAR") {
        Vec::new()
    } else if spec.trim().is_empty() {
        resolved_handles.clone()
    } else {
        match crate::modules::annotate::dimoverride::parse_spec(spec) {
            Ok(mut values) if !values.is_empty() || !resolved_handles.is_empty() => {
                values.extend(resolved_handles.iter().cloned());
                values
            }
            Ok(_) => return Some(app.finish_dispatch(cmd)),
            Err(entry) => {
                app.command_line.push_error(
                    crate::tf!("DIMOVERRIDE: invalid override \"{entry}\".").as_ref(),
                );
                return Some(app.finish_dispatch(cmd));
            }
        }
    };
    let handles = app.selected_editable_dimensions(i);
    if app.tabs[i].scene.selected_handles_in_order().is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let sel = SelectObjectsCommand::routed("DIMOVERRIDE", cmd);
        app.command_line.push_info(&sel.prompt());
        app.tabs[i].active_cmd = Some(Box::new(sel));
    } else if handles.is_empty() {
        app.command_line.push_error(
            crate::t!("DIMOVERRIDE: no editable dimensions were selected.").as_ref(),
        );
    } else {
        use crate::entities::dim_override as dov;
        app.push_undo_snapshot(i, "DIMOVERRIDE");
        for &handle in &handles {
            let doc = &mut app.tabs[i].scene.session.document;
            if values.is_empty() {
                dov::replace(doc, handle, Vec::new());
            }
            for (code, value) in &values {
                dov::set(doc, handle, *code, Some(value.clone()));
            }
        }
        app.invalidate_property_targets(i, &handles);
        app.tabs[i].dirty = true;
        app.refresh_properties();
        app.command_line.push_output(
            crate::tf!("DIMOVERRIDE: updated {} dimension(s).", handles.len()).as_ref(),
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "DIMOVERRIDE_APPLY ",
    start: start_dimoverride_apply_args,
});

/// Apply the current dimension style to the selected dimensions.
/// Overrides are cleared by default, as the reference asks; KEEP
/// leaves them in place.
fn start_dimupdate_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let argument = cmd
        .strip_prefix("DIMUPDATE")
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    let keep = matches!(argument.as_str(), "KEEP" | "YES" | "Y");
    let handles = app.selected_editable_dimensions(i);
    if app.tabs[i].scene.selected_handles_in_order().is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let sel = SelectObjectsCommand::routed("DIMUPDATE", cmd);
        app.command_line.push_info(&sel.prompt());
        app.tabs[i].active_cmd = Some(Box::new(sel));
    } else if handles.is_empty() {
        app.command_line.push_error(
            crate::t!("DIMUPDATE: no editable dimensions were selected.").as_ref(),
        );
    } else {
        use crate::entities::dim_override as dov;
        let style = app.tabs[i]
            .scene
            .session.document
            .header
            .current_dimstyle_name
            .clone();
        app.push_undo_snapshot(i, "DIMUPDATE");
        let mut updated = 0usize;
        let mut current = 0usize;
        for handle in &handles {
            if !keep {
                dov::replace(&mut app.tabs[i].scene.session.document, *handle, Vec::new());
                crate::entities::property_link::prune(
                    &mut app.tabs[i].scene.session.document,
                    *handle,
                );
            }
            let already = matches!(
                app.tabs[i].scene.session.document.get_entity(*handle),
                Some(document::EntityType::Dimension(dimension))
                    if dimension.base().style_name.eq_ignore_ascii_case(&style)
            );
            if let Some(document::EntityType::Dimension(dimension)) =
                app.tabs[i].scene.session.document.get_entity_mut(*handle)
            {
                dimension.base_mut().style_name = style.clone();
                crate::entities::dimension::reset_automatic_text_position(
                    dimension.base_mut(),
                );
            }
            app.tabs[i].scene.invalidate_dim_block_recorded(*handle);
            if already {
                current += 1;
            } else {
                updated += 1;
            }
        }
        app.tabs[i].dirty = true;
        app.refresh_properties();
        app.command_line.push_output(
            crate::tf!(
                "DIMUPDATE: applied '{}' to {} dimension(s), {} already current; overrides {}.",
                style,
                updated,
                current,
                if keep { "kept" } else { "cleared" }
            )
            .as_ref(),
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DIMUPDATE"],
    start_dimupdate_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "DIMUPDATE ",
    start: start_dimupdate_args,
});

fn start_table_2(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_table_insert();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TABLE"],
    start_table_2
));

fn start_fillet(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if selected_edge_body(app, i).is_some() {
        use crate::modules::model::edge_cmd::{EdgeOperation, SolidEdgeCommand};
        let target = selected_edge_body(app, i);
        let bodies = solid_edge_sources(app, i);
        let mut command = SolidEdgeCommand::new(
            EdgeOperation::Fillet,
            target,
            bodies,
            crate::scene::WireModel::SELECTED,
        );
        preselect_edges(app, i, target, &mut command);
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else {
        use crate::modules::draw::modify::fillet::FilletCommand;
        let entities: Vec<_> = app.tabs[i].scene.visible_entities_for_edit(|_| true);
        let all_entities: Vec<_> = entities.into_iter().map(|(_, e)| e).collect();
        let new_cmd = FilletCommand::new(
            crate::modules::draw::defaults::get_fillet_radius(),
            all_entities,
        );
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FILLET"],
    start_fillet
));

fn start_chamfer(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if selected_edge_body(app, i).is_some() {
        use crate::modules::model::edge_cmd::SolidEdgeCommand;
        let target = selected_edge_body(app, i);
        let header = &app.tabs[i].scene.session.document.header;
        let distances = (header.chamfer_distance_a, header.chamfer_distance_b);
        let bodies = solid_edge_sources(app, i);
        let mut command = SolidEdgeCommand::new_chamfer(
            target,
            bodies,
            crate::scene::WireModel::SELECTED,
            distances,
        );
        preselect_edges(app, i, target, &mut command);
        let distances = command.chamfer_distances();
        app.command_line.push_output(
            crate::tf!(
                "Distance1 = {:.4}, Distance2 = {:.4}",
                distances.0,
                distances.1
            )
            .as_ref(),
        );
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else {
        use crate::modules::draw::modify::fillet::ChamferCommand;
        let entities: Vec<_> = app.tabs[i].scene.visible_entities_for_edit(|_| true);
        let all_entities: Vec<_> = entities.into_iter().map(|(_, e)| e).collect();
        let new_cmd = ChamferCommand::new(
            crate::modules::draw::defaults::get_chamfer_dist1(),
            all_entities,
        );
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CHAMFER"],
    start_chamfer
));

/// XPLODE — explode, then give every resulting object the
/// properties named on the command line.
fn start_xplode(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.xplode_selection(i, &XplodeOverrides::default());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["XPLODE"],
    start_xplode
));

/// The contents of every visible block reference, in world space, as
/// TRIM/EXTEND boundaries tagged with the reference's handle. An external
/// reference counts too (#5127): its objects only bound, never change, so
/// the EXPLODE refusal of xrefs does not apply here.
fn trim_block_boundaries(
    app: &OpenCADStudio,
    i: usize,
) -> Vec<(document::Handle, Vec<document::EntityType>)> {
    use crate::modules::draw::modify::trim::is_trim_boundary_entity;
    let visible_inserts = app.tabs[i].scene.visible_entities_for_edit(|entity| {
        matches!(entity, document::EntityType::Insert(_))
    });
    let document = &app.tabs[i].scene.session.document;
    visible_inserts
        .into_iter()
        .filter_map(|entity| {
            let (handle, entity) = entity;
            let document::EntityType::Insert(insert) = entity else {
                return None;
            };
            let mut pieces = Vec::new();
            let mut open = vec![(insert, 0)];
            while let Some((insert, depth)) = open.pop() {
                let Some(children) = insert
                    .block_entities_from_document(document)
                    .or_else(|| xref_block_entities(document, &insert.block_name))
                else {
                    continue;
                };
                for child in insert.explode(&children) {
                    if crate::scene::block_construction::is_construction(child.common()) {
                        continue;
                    }
                    match child {
                        // A block inside the block cuts through its own
                        // contents; the limit stops one that holds itself.
                        document::EntityType::Insert(nested) => {
                            if depth < 16 {
                                open.push((nested, depth + 1));
                            }
                        }
                        // Only what can cut: text, fills and dimensions
                        // would only cost memory.
                        child if is_trim_boundary_entity(&child) => pieces.push(child),
                        _ => {}
                    }
                }
            }
            Some((handle, pieces))
        })
        .collect()
}

/// A resolved external reference's objects, moved so its base point is at
/// the origin, as `block_entities_from_document` gives an ordinary block's.
fn xref_block_entities(
    document: &document::Document,
    block_name: &str,
) -> Option<Vec<document::EntityType>> {
    let record = document.block_records.get(block_name)?;
    if !(record.flags.is_xref || record.flags.is_xref_overlay) {
        return None;
    }
    let base = match document.get_entity(record.block_entity_handle) {
        Some(document::EntityType::Block(block)) => block.base_point,
        _ => record.base_point,
    };
    let to_base = document::types::Transform::from_translation(base * -1.0);
    Some(
        record
            .entity_handles
            .iter()
            .filter_map(|handle| document.get_entity(*handle))
            .map(|entity| {
                let mut entity = entity.clone();
                crate::entities::transform::place_entity(&mut entity, &to_base);
                entity
            })
            .collect(),
    )
}

/// The plane TRIM and EXTEND work in (PROJMODE): the current UCS, or with 2
/// the view, so that curves at different depths meet where they cross on
/// screen (#5407). A UCS seen edge-on flattens everything to a line there, so
/// the view is used then too.
fn trim_projection_frame(
    app: &OpenCADStudio,
    i: usize,
) -> crate::modules::draw::modify::trim::ProjectionFrame {
    use crate::entities::ucs_xform::UcsXform;
    let rotation = app.tabs[i].scene.active_camera_rotation();
    let ucs = app.tabs[i].ucs_xform();
    let view_z = (rotation * glam::Vec3::Z).as_dvec3();
    let edge_on = ucs.axes().3.dot(view_z).abs() < 1e-6;
    let frame = if app.prefs.proj_mode == 2 || edge_on {
        // The camera turns in f32: clear its rounding noise, so a front view's
        // axes are exactly world X and Z and curves keep exact normals.
        let axis = |v: glam::Vec3| {
            let [x, y, z] = v
                .as_dvec3()
                .to_array()
                .map(|c| if c.abs() < 1e-6 { 0.0 } else { c });
            document::types::Vector3::new(x, y, z)
        };
        let mut view = document::tables::Ucs::new("*VIEW*");
        view.x_axis = axis(rotation * glam::Vec3::X);
        view.y_axis = axis(rotation * glam::Vec3::Y);
        view.origin = app.tabs[i]
            .active_ucs
            .as_ref()
            .map_or(document::types::Vector3::ZERO, |ucs| ucs.origin);
        UcsXform::from_ucs(&view)
    } else {
        ucs
    };
    crate::modules::draw::modify::trim::ProjectionFrame::new(frame)
}

fn start_trim(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::modify::trim::{is_trim_boundary_entity, TrimCommand};
    // Only curves cut or get cut: text and the like stay out of
    // the working copy (#1978), and a block reference cuts only
    // through its contents, added below (#2192). HATCH fills have
    // their own renderer, so visible top-level hatches are added
    // for the hatch trim solver. A multiline is trimmed but never
    // cuts (#2068), and so is a linear or aligned dimension (#3434).
    let mut entities = app.tabs[i].scene.visible_entities_for_edit(|entity| {
        is_trim_boundary_entity(entity)
            || matches!(
                entity,
                document::EntityType::MLine(_) | document::EntityType::Dimension(_)
            )
    });
    let mut seen: std::collections::HashSet<document::Handle> =
        entities.iter().map(|(handle, _)| *handle).collect();
    for handle in app.tabs[i].scene.visible_hatch_handles_for_edit() {
        if seen.insert(handle) {
            if let Some(entity) =
                app.tabs[i].scene.session.document.get_entity(handle).cloned()
            {
                entities.push((handle, entity));
            }
        }
    }
    let initial_edges: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .filter(|(_, entity)| {
            is_trim_boundary_entity(entity)
                || matches!(entity, document::EntityType::Insert(_))
        })
        .map(|(handle, _)| handle)
        .collect();
    let frame = trim_projection_frame(app, i);
    let all_entities = frame.entities_in(entities.into_iter().map(|(_, e)| e).collect());
    let block_boundaries = trim_block_boundaries(app, i)
        .into_iter()
        .map(|(handle, entities)| (handle, frame.entities_in(entities)))
        .collect();
    let mut new_cmd = TrimCommand::with_block_boundaries(
        all_entities,
        block_boundaries,
        initial_edges,
    );
    new_cmd.frame = frame;
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TRIM"],
    start_trim
));

/// DIMOVERRIDELIST: print every dimension variable that the
/// selected dimensions override, one `DIMTXT = 4.0000` line per
/// variable, or "No overrides." when none is overridden.
fn start_dimoverridelist(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let handles = app.selected_editable_dimensions(i);
    if handles.is_empty() {
        app.command_line
            .push_output(crate::t!("No dimensions selected.").as_ref());
        return Some(app.finish_dispatch(cmd));
    }
    use crate::entities::dim_override as dov;
    let doc = &app.tabs[i].scene.session.document;
    let block_name = |handle: document::Handle| {
        doc.block_records
            .iter()
            .find(|record| record.handle == handle)
            .map(|record| record.name.clone())
            .unwrap_or_else(|| "?".to_string())
    };
    let style_name = |handle: document::Handle| {
        doc.text_styles
            .iter()
            .find(|style| style.handle == handle)
            .map(|style| style.name.clone())
            .unwrap_or_else(|| "?".to_string())
    };
    let format_value = |code: i16, value: &document::xdata::XDataValue| {
        use document::xdata::XDataValue as V;
        match value {
            V::Real(v) => dov::real_text(code, *v),
            V::Integer16(v) => v.to_string(),
            V::Integer32(v) => v.to_string(),
            V::String(s) => s.clone(),
            V::Handle(handle) => {
                if code == dov::DIMTXSTY {
                    style_name(*handle)
                } else if matches!(code, dov::DIMBLK | dov::DIMBLK1 | dov::DIMBLK2 | dov::DIMLDRBLK) {
                    block_name(*handle)
                } else {
                    handle.to_string()
                }
            }
            other => format!("{other:?}"),
        }
    };
    let mut any = false;
    for handle in &handles {
        let Some(entity) = doc.get_entity(*handle) else {
            continue;
        };
        let common = match &entity {
            document::EntityType::Dimension(dimension) => &dimension.base().common,
            _ => continue,
        };
        let pairs = dov::pairs(&common.extended_data);
        if pairs.is_empty() {
            continue;
        }
        any = true;
        app.command_line
            .push_output(crate::tf!("Dimension {handle}:").as_ref());
        for (code, value) in pairs {
            let Some((name, _kind)) = dov::variable_for_code(code) else {
                continue;
            };
            app.command_line.push_output(
                crate::tf!("{} = {}", name, format_value(code, &value)).as_ref(),
            );
        }
    }
    if !any {
        app.command_line
            .push_output(crate::t!("No overrides.").as_ref());
    }
    Some(app.finish_dispatch(cmd))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DIMOVERRIDELIST"],
    start_dimoverridelist
));

fn start_dimdisassociate(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let handles = app.selected_editable_dimensions(i);
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        app.tabs[i].scene.session.deselect_all();
        let sel = if cmd == "DIMDISASSOCIATE" {
            app.command_line
                .push_info(&crate::t!("Select dimensions to disassociate ..."));
            SelectObjectsCommand::associative_dimensions(cmd, cmd, "Select objects:")
        } else {
            app.command_line
                .push_info(&crate::t!("Select dimensions to reassociate ..."));
            SelectObjectsCommand::with_keyword(
                cmd,
                cmd,
                "Select objects or [Disassociated]:",
                "Disassociated",
                "D",
                || {
                    crate::command::CmdResult::Dispatch(
                        "_DIMREASSOCIATE_DISASSOCIATED".into(),
                    )
                },
            )
        };
        app.command_line.push_info(&sel.prompt());
        app.tabs[i].active_cmd = Some(Box::new(sel));
    } else if cmd == "DIMDISASSOCIATE" {
        app.push_undo_snapshot(i, "DIMDISASSOCIATE");
        let count = handles
            .iter()
            .filter(|&&handle| app.tabs[i].scene.detach_dimension_association(handle))
            .count();
        app.invalidate_property_targets(i, &handles);
        app.tabs[i].dirty |= count > 0;
        app.command_line
            .push_output(crate::tf!("{count} disassociated.").as_ref());
    } else {
        // Each dimension's definition points are asked in turn.
        use crate::modules::annotate::dimreassociate::{
            DimReassociateCommand, ReassociateKind,
        };
        let scene = &app.tabs[i].scene;
        let v = |p: document::types::Vector3| glam::DVec3::new(p.x, p.y, p.z);
        let (items, points): (Vec<_>, Vec<_>) = handles
            .iter()
            .filter_map(|&handle| {
                let dimension = scene
                    .session.document
                    .get_entity(handle)
                    .and_then(crate::entities::dimension::as_dimension)?;
                let points = match dimension {
                    document::entities::Dimension::Linear(d) => {
                        vec![v(d.first_point), v(d.second_point)]
                    }
                    document::entities::Dimension::Aligned(d) => {
                        vec![v(d.first_point), v(d.second_point)]
                    }
                    document::entities::Dimension::Angular3Pt(d) => {
                        vec![v(d.angle_vertex), v(d.first_point), v(d.second_point)]
                    }
                    document::entities::Dimension::Ordinate(d) => {
                        vec![v(d.feature_location)]
                    }
                    _ => Vec::new(),
                };
                let kind = match dimension {
                    document::entities::Dimension::Linear(_)
                    | document::entities::Dimension::Aligned(_) => {
                        ReassociateKind::Linear
                    }
                    document::entities::Dimension::Angular3Pt(_) => {
                        ReassociateKind::Angular3
                    }
                    document::entities::Dimension::Angular2Ln(_) => {
                        ReassociateKind::Angular2
                    }
                    document::entities::Dimension::Radius(_)
                    | document::entities::Dimension::Diameter(_) => {
                        ReassociateKind::Radial
                    }
                    document::entities::Dimension::Ordinate(_) => {
                        ReassociateKind::Ordinate
                    }
                    _ => return None,
                };
                Some(((handle, kind), points))
            })
            .unzip();
        app.tabs[i].scene.session.deselect_all();
        if !items.is_empty() {
            let command = DimReassociateCommand::new(items, points);
            app.command_line.push_info(&command.prompt());
            app.command_line.set_step_options(command.options());
            app.tabs[i].active_cmd = Some(Box::new(command));
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DIMDISASSOCIATE", "DIMREASSOCIATE"],
    start_dimdisassociate
));

/// The Dimensions panel's text buttons: pick, then the option.
fn start_dimtedit_at(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
    option: &'static str,
) -> Option<Task<Message>> {
    use crate::modules::annotate::dimtedit::DimTeditCommand;
    let cmd = DimTeditCommand::with_option(option);
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["DIMTEDIT_ANGLE"],
    |app, cmd, i| start_dimtedit_at(app, cmd, i, "A")
));
inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["DIMTEDIT_LEFT"],
    |app, cmd, i| start_dimtedit_at(app, cmd, i, "L")
));
inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["DIMTEDIT_CENTER"],
    |app, cmd, i| start_dimtedit_at(app, cmd, i, "C")
));
inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["DIMTEDIT_RIGHT"],
    |app, cmd, i| start_dimtedit_at(app, cmd, i, "R")
));

/// MLEADEREDIT under the name `name`, which also says whether it adds or
/// removes leaders.
fn start_mleaderedit(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
    name: &'static str,
) -> Option<Task<Message>> {
    use crate::modules::annotate::mleader_edit::MLeaderEditCommand;
    let mut cmd = MLeaderEditCommand::new(name);
    // A single preselected multileader is the one edited.
    let selected = app.tabs[i].scene.selected_entities();
    if let [(handle, document::EntityType::MultiLeader(ml))] = selected.as_slice() {
        cmd = cmd.with_target(*handle, (**ml).clone());
        app.tabs[i].scene.replace_selection(Default::default());
    }
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MLEADEREDIT"],
    |app, cmd, i| start_mleaderedit(app, cmd, i, "MLEADEREDIT")
));
inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["AIMLEADEREDITADD"],
    |app, cmd, i| start_mleaderedit(app, cmd, i, "AIMLEADEREDITADD")
));
inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["AIMLEADEREDITREMOVE"],
    |app, cmd, i| start_mleaderedit(app, cmd, i, "AIMLEADEREDITREMOVE")
));

#[cfg(test)]
mod typed_unit_tests {
    use crate::app::OpenCADStudio;

    /// Survey coordinates: an f32 there steps by 3 cm in X, a third of this
    /// window, so the view and the drawing's extents moved off the geometry.
    #[test]
    fn zooms_and_extents_are_exact_at_survey_coordinates() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let _ = app.run_command_line("LINE 500000.01,300000.01 500000.11,300000.06 ");

        let (min, max) = app.tabs[i].scene.model_space_extents_exact().unwrap();
        for (got, want) in [
            (min.x, 500_000.01),
            (min.y, 300_000.01),
            (max.x, 500_000.11),
            (max.y, 300_000.06),
        ] {
            assert!((got - want).abs() < 1e-6, "extents: got {got}, want {want}");
        }

        let view = |app: &OpenCADStudio| {
            let camera = app.tabs[i].scene.navigation_camera();
            (camera.target.x, camera.target.y, 2.0 * f64::from(camera.ortho_size()))
        };
        let _ = app.run_command_line("ZOOM C 500000.01,300000.01 0.1");
        let (x, y, height) = view(&app);
        assert!((x - 500_000.01).abs() < 1e-6 && (y - 300_000.01).abs() < 1e-6, "{x}, {y}");
        assert!(height.is_finite() && height >= 0.1 - 1e-6, "{height}");

        app.handle_zoom_to_window(
            glam::DVec3::new(500_000.01, 300_000.01, 0.0),
            glam::DVec3::new(500_000.11, 300_000.06, 0.0),
        );
        let (x, y, _) = view(&app);
        assert!((x - 500_000.06).abs() < 1e-6 && (y - 300_000.035).abs() < 1e-6, "{x}, {y}");
    }
}
