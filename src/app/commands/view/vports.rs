//! VPORTS: tiling the model view and the viewport arrangements of a layout.

use super::*;

/// Drawing variable holding the saved viewport-configuration names, one per
/// line, so LIST can enumerate them.
const VPORTSCONFIG_INDEX: &str = "VPORTSCONFIGS";

fn vports_config_key(name: &str) -> String {
    format!("VPORTSCONFIG:{}", name.trim().to_uppercase())
}

fn vports_config_names(doc: &document::Document) -> Vec<String> {
    crate::io::drawing_variable(doc, VPORTSCONFIG_INDEX)
        .map(|value| {
            value
                .lines()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn vports_config_remember(doc: &mut document::Document, name: &str) {
    let mut names = vports_config_names(doc);
    if names.iter().any(|n| n.eq_ignore_ascii_case(name.trim())) {
        return;
    }
    names.push(name.trim().to_string());
    crate::io::set_drawing_variable(doc, VPORTSCONFIG_INDEX, &names.join("\n"));
}

fn vports_config_forget(doc: &mut document::Document, name: &str) {
    let names: Vec<String> = vports_config_names(doc)
        .into_iter()
        .filter(|n| !n.eq_ignore_ascii_case(name.trim()))
        .collect();
    crate::io::set_drawing_variable(doc, VPORTSCONFIG_INDEX, &names.join("\n"));
}

fn parse_vport_rects(value: &str) -> Vec<(f64, f64, f64, f64)> {
    value
        .split(';')
        .filter_map(|entry| {
            let mut parts = entry.split(',');
            let rect = (
                parts.next()?.trim().parse::<f64>().ok()?,
                parts.next()?.trim().parse::<f64>().ok()?,
                parts.next()?.trim().parse::<f64>().ok()?,
                parts.next()?.trim().parse::<f64>().ok()?,
            );
            (rect.2 > 0.0 && rect.3 > 0.0).then_some(rect)
        })
        .collect()
}

/// ── VPORTS — list or create preset viewport configurations ────
/// VPORTS                    list the viewports in this layout
/// VPORTS 2H|2V|4|SINGLE     apply a preset arrangement
/// VPORTS SAVE <name>        save the current rectangles
/// VPORTS RESTORE <name>     re-create them
/// VPORTS LIST / DELETE <n>  manage the saved configurations
/// -VPORTS is the scriptable alias.
pub(super) fn start_vports_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let line = cmd.trim_start_matches('-');
    let mut words = line.split_whitespace();
    words.next(); // VPORTS
    let sub = words.next().unwrap_or("").to_uppercase();
    let tail: Vec<&str> = words.collect();
    let scene = &app.tabs[i].scene;
    match sub.as_str() {
        "SAVE" => {
            save_vports_config(app, i, tail.first().copied());
            return Some(Task::none());
        }
        "RESTORE" => {
            restore_vports_config(app, i, tail.first().copied());
            return Some(Task::none());
        }
        "LIST" => {
            list_vports_configs(app, i);
            return Some(Task::none());
        }
        "DELETE" | "DEL" => {
            delete_vports_config(app, i, tail.first().copied());
            return Some(Task::none());
        }
        _ => {}
    }
    if scene.session.current_layout == "Model" {
        // Bare VPORTS → ask for the configuration interactively;
        // the next command-line entry supplies it.
        if sub.is_empty() {
            app.pending.awaiting_vports = true;
            app.command_line.push_info(
                crate::t!("VPORTS  Configuration [SIngle/2H/2V/4]:").as_ref(),
            );
            return Some(app.focus_cmd_input());
        }
        tile_model_view(app, i, &sub);
    } else if sub.is_empty() {
        list_viewports(app, i);
    } else {
        // ── Preset arrangement: new viewports in an area ─────
        // Asks for the area (Fit = the printable area) and adds
        // the viewports there; existing ones stay.
        use crate::modules::layout::mview::MviewCommand;
        let layout = scene.session.current_layout.clone();
        let paper_bounds = scene
            .printable_area_limits()
            .or_else(|| scene.paper_limits())
            .unwrap_or(((0.0, 0.0), (297.0, 210.0)));
        match MviewCommand::with_tiles(layout, paper_bounds, &sub) {
            Some(new_cmd) => {
                app.command_line.push_info(&new_cmd.prompt());
                app.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }
            None => app.command_line.push_error(
                crate::t!("VPORTS: unknown option. Use VPORTS 2H | 2V | 4 | SINGLE")
                    .as_ref(),
            ),
        }
    }
    Some(app.finish_dispatch(command_text))
}

/// VPORTS SAVE: the rectangles of this layout's viewports, under a name.
fn save_vports_config(app: &mut OpenCADStudio, i: usize, name: Option<&str>) {
    let scene = &app.tabs[i].scene;
    let Some(name) = name else {
        app.command_line.push_error(
            crate::t!("VPORTS SAVE: name the configuration.").as_ref(),
        );
        return;
    };
    if scene.session.current_layout == "Model" {
        app.command_line.push_error(
            crate::t!("VPORTS SAVE: switch to a paper layout first.").as_ref(),
        );
        return;
    }
    let layout_block = scene.current_layout_block_handle_pub();
    let rects: Vec<(f64, f64, f64, f64)> = scene
        .session.document
        .entities()
        .filter_map(|e| match e {
            document::EntityType::Viewport(vp)
                if vp.id > 1 && vp.common.owner_handle == layout_block =>
            {
                Some((vp.center.x, vp.center.y, vp.width, vp.height))
            }
            _ => None,
        })
        .collect();
    if rects.is_empty() {
        app.command_line.push_error(
            crate::t!("VPORTS SAVE: this layout has no viewports.").as_ref(),
        );
        return;
    }
    let value = rects
        .iter()
        .map(|(x, y, w, h)| format!("{x:.9},{y:.9},{w:.9},{h:.9}"))
        .collect::<Vec<_>>()
        .join(";");
    let key = vports_config_key(name);
    crate::io::set_drawing_variable(
        &mut app.tabs[i].scene.session.document,
        &key,
        &value,
    );
    vports_config_remember(&mut app.tabs[i].scene.session.document, name);
    app.tabs[i].dirty = true;
    app.command_line.push_output(
        crate::tf!(
            "VPORTS: saved configuration '{}' with {} viewport(s).",
            name,
            rects.len()
        )
        .as_ref(),
    );
}

/// VPORTS RESTORE: the viewports of a saved configuration.
fn restore_vports_config(app: &mut OpenCADStudio, i: usize, name: Option<&str>) {
    let scene = &app.tabs[i].scene;
    let Some(name) = name else {
        app.command_line.push_error(
            crate::t!("VPORTS RESTORE: name the configuration.").as_ref(),
        );
        return;
    };
    if scene.session.current_layout == "Model" {
        app.command_line.push_error(
            crate::t!("VPORTS RESTORE: switch to a paper layout first.")
                .as_ref(),
        );
        return;
    }
    let key = vports_config_key(name);
    let Some(value) = crate::io::drawing_variable(&scene.session.document, &key)
        .filter(|value| !value.trim().is_empty())
    else {
        app.command_line.push_error(
            crate::tf!("VPORTS: no saved configuration named '{name}'.")
                .as_ref(),
        );
        return;
    };
    let rects = parse_vport_rects(&value);
    if rects.is_empty() {
        app.command_line.push_error(
            crate::tf!("VPORTS: configuration '{name}' holds no rectangles.")
                .as_ref(),
        );
        return;
    }
    let n = app.apply_viewport_rects(i, &rects, "RESTORE");
    app.command_line.push_output(
        crate::tf!("VPORTS: restored '{name}' with {n} viewport(s).").as_ref(),
    );
}

/// VPORTS LIST: the saved configurations.
fn list_vports_configs(app: &mut OpenCADStudio, i: usize) {
    let scene = &app.tabs[i].scene;
    let names = vports_config_names(&scene.session.document);
    if names.is_empty() {
        app.command_line
            .push_info(crate::t!("No saved viewport configurations.").as_ref());
    } else {
        app.command_line
            .push_output(crate::t!("Saved viewport configurations:").as_ref());
        for name in names {
            let rects = crate::io::drawing_variable(
                &scene.session.document,
                &vports_config_key(&name),
            )
            .map(|value| parse_vport_rects(&value).len())
            .unwrap_or(0);
            app.command_line.push_output(
                crate::tf!("  {name}  ({rects} viewport(s))").as_ref(),
            );
        }
    }
}

/// VPORTS DELETE: forgets a saved configuration.
fn delete_vports_config(app: &mut OpenCADStudio, i: usize, name: Option<&str>) {
    let scene = &app.tabs[i].scene;
    let Some(name) = name else {
        app.command_line.push_error(
            crate::t!("VPORTS DELETE: name the configuration.").as_ref(),
        );
        return;
    };
    let key = vports_config_key(name);
    if crate::io::drawing_variable(&scene.session.document, &key)
        .filter(|value| !value.trim().is_empty())
        .is_none()
    {
        app.command_line.push_error(
            crate::tf!("VPORTS: no saved configuration named '{name}'.")
                .as_ref(),
        );
        return;
    }
    app.push_undo_snapshot(i, "VPORTS DELETE");
    crate::io::set_drawing_variable(&mut app.tabs[i].scene.session.document, &key, "");
    vports_config_forget(&mut app.tabs[i].scene.session.document, name);
    app.tabs[i].dirty = true;
    app.command_line
        .push_output(crate::tf!("VPORTS: deleted '{name}'.").as_ref());
}

/// The panes of a VPORTS option in model space, and how many there are.
fn model_panes(option: &str) -> Option<(iced::widget::pane_grid::Configuration<usize>, usize)> {
    // Model space: split the tiled viewport layout via pane_grid.
    use iced::widget::pane_grid::{Axis, Configuration as C};
    let split_at = |axis, ratio, a, b| C::Split {
        axis,
        ratio,
        a: Box::new(a),
        b: Box::new(b),
    };
    let split = |axis, a, b| split_at(axis, 0.5, a, b);
    // Three equal bands: a third, then half of the rest.
    let thirds = |axis| {
        split_at(
            axis,
            1.0 / 3.0,
            C::Pane(0),
            split(axis, C::Pane(1), C::Pane(2)),
        )
    };
    match option {
        "SINGLE" | "SI" | "1" => Some((C::Pane(0), 1)),
        "2H" | "2" => Some((split(Axis::Horizontal, C::Pane(0), C::Pane(1)), 2)),
        "2V" => Some((split(Axis::Vertical, C::Pane(0), C::Pane(1)), 2)),
        // Three: the big one on the named side.
        "3R" | "3" => Some((
            split(
                Axis::Vertical,
                split(Axis::Horizontal, C::Pane(0), C::Pane(1)),
                C::Pane(2),
            ),
            3,
        )),
        "3L" => Some((
            split(
                Axis::Vertical,
                C::Pane(0),
                split(Axis::Horizontal, C::Pane(1), C::Pane(2)),
            ),
            3,
        )),
        "3A" => Some((
            split(
                Axis::Horizontal,
                C::Pane(0),
                split(Axis::Vertical, C::Pane(1), C::Pane(2)),
            ),
            3,
        )),
        "3B" => Some((
            split(
                Axis::Horizontal,
                split(Axis::Vertical, C::Pane(0), C::Pane(1)),
                C::Pane(2),
            ),
            3,
        )),
        "3V" => Some((thirds(Axis::Vertical), 3)),
        "3H" => Some((thirds(Axis::Horizontal), 3)),
        "4" => Some((
            split(
                Axis::Vertical,
                split(Axis::Horizontal, C::Pane(0), C::Pane(2)),
                split(Axis::Horizontal, C::Pane(1), C::Pane(3)),
            ),
            4,
        )),
        _ => None,
    }
}

/// VPORTS in model space: tiles the view.
fn tile_model_view(app: &mut OpenCADStudio, i: usize, option: &str) {
    match model_panes(option) {
        Some((config, n)) => {
            app.tabs[i].scene.set_model_panes(config);
            // The panes' sizes now, not at the next frame: a ZOOM run
            // straight after (a script, CVPORT) fits the pane it is in,
            // not the whole canvas.
            let (vw, vh) = app.tabs[i].scene.selection.borrow().view.vp_size;
            app.tabs[i].scene.sync_tiles_from_panes(vw, vh);
            app.tabs[i].scene.epochs.camera_generation += 1;
            app.command_line
                .push_output(crate::tf!("VPORTS: {n} viewport(s).").as_ref());
        }
        None => {
            app.command_line.push_error(
                crate::t!("VPORTS: use SINGLE | 2H | 2V | 4.").as_ref(),
            );
        }
    }
}

/// VPORTS on its own in a layout: its viewports.
fn list_viewports(app: &mut OpenCADStudio, i: usize) {
    let scene = &app.tabs[i].scene;
    // ── List existing viewports ──────────────────────────
    let layout_block = scene.current_layout_block_handle_pub();
    let viewports: Vec<_> = scene
        .session.document
        .entities()
        .filter_map(|e| {
            if let document::EntityType::Viewport(vp) = e {
                if vp.id > 1 && vp.common.owner_handle == layout_block {
                    Some((
                        vp.id,
                        vp.center,
                        vp.width,
                        vp.height,
                        crate::scene::vp_effective_scale(
                            vp.custom_scale,
                            vp.view_height,
                            vp.height,
                        ),
                        vp.is_on(),
                        vp.status.locked,
                    ))
                } else {
                    None
                }
            } else {
                None
            }
        })
        .collect();
    if viewports.is_empty() {
        app.command_line.push_info(crate::t!("No viewports. Use MVIEW to create one, or VPORTS 2H / 2V / 4 / SINGLE.").as_ref());
    } else {
        app.command_line.push_output(
            crate::tf!(
                "{} viewport(s) in layout \"{}\":",
                viewports.len(),
                scene.session.current_layout
            )
            .as_ref(),
        );
        for (id, center, w, h, scale, is_on, locked) in &viewports {
            let state = match (is_on, locked) {
                (true, true) => "On, Locked",
                (true, false) => "On",
                (false, _) => "Off",
            };
            app.command_line.push_output(crate::tf!(
                "  VP #{id}: {w:.1}×{h:.1} @ ({:.1},{:.1})  scale={scale:.4}  [{state}]",
                center.x, center.y
            ).as_ref());
        }
    }
}

impl OpenCADStudio {
    /// Replace the current layout's user viewports with `rects`
    /// (`cx, cz, width, height`), returning how many were created.
    fn apply_viewport_rects(
        &mut self,
        i: usize,
        rects: &[(f64, f64, f64, f64)],
        label: &str,
    ) -> usize {
        let layout_name = self.tabs[i].scene.session.current_layout.clone();
        let layout_block = self.tabs[i].scene.current_layout_block_handle_pub();
        let to_erase: Vec<document::Handle> = self.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|e| match e {
                document::EntityType::Viewport(vp)
                    if vp.id > 1 && vp.common.owner_handle == layout_block =>
                {
                    Some(vp.common.handle)
                }
                _ => None,
            })
            .collect();
        if to_erase
            .iter()
            .any(|handle| self.tabs[i].scene.is_layer_locked(*handle))
        {
            self.command_line
                .push_error(crate::t!("VPORTS: unlock existing viewport layers first.").as_ref());
            return 0;
        }
        self.push_undo_snapshot(i, label);
        self.tabs[i].scene.erase_entities(&to_erase);
        let layer = self.new_variable_layer(i, "VIEWPORTLAYER");
        let mut created = 0usize;
        for (cx, cy, w, h) in rects {
            let mut vp = document::entities::Viewport::new();
            vp.common.layer = layer.clone();
            vp.center = document::types::Vector3::new(*cx, *cy, 0.0);
            vp.width = *w;
            vp.height = *h;
            vp.id = 2; // re-numbered below
            ocs_model::entities::layout_sheet::show_ucs_icon_at_origin(&mut vp);
            match self.tabs[i]
                .scene
                .session.document
                .add_entity_to_layout(document::EntityType::Viewport(Box::new(vp)), &layout_name)
            {
                Ok(handle) => {
                    self.tabs[i].scene.auto_fit_viewport(handle);
                    created += 1;
                }
                Err(e) => {
                    self.command_line
                        .push_error(crate::tf!("VPORTS: {e}").as_ref());
                }
            }
        }
        let layout_block = self.tabs[i].scene.current_layout_block_handle_pub();
        let mut id_counter = 2_i16;
        let handles: Vec<document::Handle> = self.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|e| match e {
                document::EntityType::Viewport(vp)
                    if vp.id >= 2 && vp.common.owner_handle == layout_block =>
                {
                    Some(vp.common.handle)
                }
                _ => None,
            })
            .collect();
        for h in handles {
            if let Some(document::EntityType::Viewport(vp)) =
                self.tabs[i].scene.session.document.get_entity_mut(h)
            {
                vp.id = id_counter;
                id_counter += 1;
            }
        }
        self.tabs[i].dirty = true;
        created
    }
}
