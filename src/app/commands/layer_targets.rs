//! Which layer a layer command acts on: that of the object, or, for a click
//! on a part of a block or an external reference, the one that shows the
//! part. Also the settings of LAYFRZ and LAYOFF that decide it, LAYDEL and
//! LAYVPI.

use super::*;
use crate::command::KeywordCommand;
use crate::modules::draw::layers::{laydel, layvpi::LayVpiCommand};

/// The commands that gather a selection and act on the layers of it.
const GATHERING: [&str; 4] = ["LAYFRZ", "LAYLCK", "LAYULK", "LAYOFF"];

/// What a click on a part of a reference means (`layer_pick_nesting`).
const NESTING: [(&str, &str); 3] = [("Entity", "ENTITY"), ("Block", "BLOCK"), ("None", "NONE")];

impl OpenCADStudio {
    /// Whether the running command wants the layer of the clicked part.
    pub(in crate::app) fn gathers_layers(&self, i: usize) -> bool {
        self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|cmd| GATHERING.contains(&cmd.reported_name()))
    }

    /// The layer a click means for `handle`, when `part` is the layer that
    /// shows the clicked part of it.
    pub(in crate::app) fn clicked_layer(&self, i: usize, handle: document::Handle, part: &str) -> Option<String> {
        let document = &self.tabs[i].scene.session.document;
        let document::EntityType::Insert(insert) = document.get_entity(handle)? else {
            return None;
        };
        let by_part = match self.prefs.layer_pick_nesting {
            0 => true,
            1 => document.block_records.get(&insert.block_name).is_some_and(|record| record.flags.is_xref),
            _ => false,
        };
        by_part.then(|| part.to_string())
    }

    /// The layers the selected objects stand for. The parts clicked while
    /// they were gathered are used up.
    pub(in crate::app) fn take_picked_layers(&mut self, i: usize) -> rustc_hash::FxHashSet<String> {
        let parts = std::mem::take(&mut self.selection_ui.clicked_parts);
        let mut layers = rustc_hash::FxHashSet::default();
        for (handle, entity) in self.tabs[i].scene.selected_entities() {
            let before = layers.len();
            let clicked = parts.iter().filter(|(picked, _)| *picked == handle);
            let mut any = false;
            for (_, part) in clicked {
                if let Some(layer) = self.clicked_layer(i, handle, part) {
                    layers.insert(layer);
                    any = true;
                }
            }
            if !any && before == layers.len() {
                layers.insert(entity.common().layer.clone());
            }
        }
        layers
    }

    fn show_step(&mut self, i: usize) {
        if let Some((prompt, options)) = self.tabs[i].active_cmd.as_ref().map(|c| (c.prompt(), c.options())) {
            self.command_line.push_info(&prompt);
            self.command_line.set_step_options(options);
        }
    }

    pub(in crate::app) fn layer_names(&self, i: usize) -> Vec<String> {
        self.tabs[i].scene.session.document.layers.names().map(str::to_string).collect()
    }

    /// LAYDEL: the layers go, and every object on them, as one undo step.
    pub(in crate::app) fn delete_layers(&mut self, i: usize, layers: &[String]) {
        self.push_undo_snapshot(i, "LAYDEL");
        for layer in layers {
            let handles: Vec<document::Handle> = self.tabs[i]
                .scene
                .session
                .document
                .entities()
                .filter(|e| e.common().layer.eq_ignore_ascii_case(layer))
                .map(|e| e.common().handle)
                .collect();
            let n = handles.len();
            if !handles.is_empty() {
                self.tabs[i].scene.erase_entities(&handles);
            }
            self.tabs[i].scene.session.document.layers.remove(layer);
            self.command_line
                .push_output(crate::tf!("LAYDEL: deleted layer \"{layer}\" and {n} object(s).").as_ref());
        }
        self.tabs[i].dirty = true;
        self.refresh_layer_panel();
    }

    /// LAYVPI: freeze `layer` in every viewport of the layouts but `viewport`.
    pub(in crate::app) fn isolate_layer_in_viewport(&mut self, layer: &str, viewport: document::Handle) {
        let i = self.active_tab;
        let scene = &self.tabs[i].scene;
        let handle = scene.session.document.layers.get(layer).map(|layer| layer.handle);
        let others: Vec<document::Handle> = scene
            .session
            .document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Viewport(vp)
                    if vp.common.handle != viewport
                        && scene.is_content_viewport_in_layout(vp, vp.common.owner_handle) =>
                {
                    Some(vp.common.handle)
                }
                _ => None,
            })
            .collect();
        let (frozen, _) = self.update_viewport_layer_freeze(&others, handle.as_slice(), &[]);
        // Also with nothing left to freeze: one undo step for each pick, so
        // the command's Undo takes back the right one.
        if frozen == 0 {
            self.push_undo_snapshot(i, "LAYVPI");
        }
        let n = others.len();
        self.command_line.push_info(
            crate::tf!("Layer \"{layer}\" has been frozen in all viewports but the current one ({n}).").as_ref(),
        );
        self.show_step(i);
    }

    /// VPLAYER `?`: the layers frozen in one viewport.
    pub(in crate::app) fn list_viewport_layers(&mut self, viewport: document::Handle) {
        let i = self.active_tab;
        let document = &self.tabs[i].scene.session.document;
        let frozen: Vec<String> = match document.get_entity(viewport) {
            Some(document::EntityType::Viewport(vp)) => document
                .layers
                .iter()
                .filter(|layer| vp.frozen_layers.contains(&layer.handle))
                .map(|layer| layer.name.clone())
                .collect(),
            _ => Vec::new(),
        };
        if frozen.is_empty() {
            self.command_line.push_info(crate::t!("VPLAYER: no frozen layers in that viewport.").as_ref());
        } else {
            self.command_line
                .push_info(crate::tf!("VPLAYER: frozen layers: {}", frozen.join(", ")).as_ref());
        }
        self.show_step(i);
    }
}

fn start_laydel(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let command = laydel::LayDelCommand::new(app.layer_names(i), &app.tabs[i].active_layer);
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].active_cmd = Some(Box::new(command));
    app.show_step(i);
    Some(Task::batch([app.command_interaction_index_task(), app.finish_dispatch(command_text)]))
}

inventory::submit!(AppCommandStart::new(&["LAYDEL"], start_laydel));

/// `LAYDEL <name>`: at once, for scripts.
fn start_laydel_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let name = command_text.trim_start_matches("LAYDEL").trim();
    if name.is_empty() {
        app.command_line.push_error(crate::t!("Usage: LAYDEL <layer name>").as_ref());
        return Some(Task::none());
    }
    let Some(layer) = app.layer_names(i).into_iter().find(|k| k.eq_ignore_ascii_case(name)) else {
        app.command_line
            .push_error(crate::tf!("LAYDEL: no layer named \"{name}\".").as_ref());
        return Some(Task::none());
    };
    if let Some(message) = laydel::refusal(&layer, &app.tabs[i].active_layer) {
        app.command_line.push_error(&message);
        return Some(Task::none());
    }
    app.delete_layers(i, &[layer]);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(AppCommandPrefix { prefix: "LAYDEL ", start: start_laydel_args });

fn start_layvpi(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let Some(viewport) = app.layout_viewport(i) else {
        app.command_line
            .push_error(crate::t!("LAYVPI: enter a viewport of a layout first (double-click or MS).").as_ref());
        return Some(app.finish_dispatch(command_text));
    };
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].active_cmd = Some(Box::new(LayVpiCommand::new(viewport)));
    app.show_step(i);
    Some(Task::batch([app.command_interaction_index_task(), app.finish_dispatch(command_text)]))
}

inventory::submit!(AppCommandStart::new(&["LAYVPI"], start_layvpi));

/// The settings of LAYFRZ and LAYOFF: `<command> SETTINGS [<setting>
/// [<value>]]`. A value is stored, and the command starts.
fn start_layer_settings(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let freeze = command_text.starts_with("LAYFRZ");
    let mut words = command_text.split_whitespace().skip(1).filter(|word| *word != "SETTINGS" && *word != "MODE");
    let (setting, value) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    let pick = |name, prompt, options: Vec<(&'static str, &'static str)>, current: &'static str| {
        let options = options.into_iter().map(|(label, keyword)| (label, keyword, None)).collect();
        KeywordCommand::new(name, prompt, options).with_default(current)
    };
    let command = match (setting, value) {
        ("VIEWPORTS", "") if freeze => pick(
            "LAYFRZ SETTINGS VIEWPORTS",
            "LAYFRZ  In a viewport of a layout, freeze the layer in [All viewports/Current viewport]:",
            vec![("All viewports", "ALL"), ("Current viewport", "CURRENT")],
            if app.prefs.layfrz_all_viewports { "ALL" } else { "CURRENT" },
        ),
        ("VIEWPORTS", "") => pick(
            "LAYOFF SETTINGS VIEWPORTS",
            "LAYOFF  In a viewport of a layout, turn the layer off in [All viewports/Current viewport]:",
            vec![("All viewports", "ALL"), ("Current viewport", "CURRENT")],
            if app.prefs.layoff_current_viewport { "CURRENT" } else { "ALL" },
        ),
        ("NESTING", "") => pick(
            if freeze { "LAYFRZ SETTINGS NESTING" } else { "LAYOFF SETTINGS NESTING" },
            "A click on a part of a block or a reference means the layer of [Entity/Block/None]:",
            NESTING.to_vec(),
            NESTING[usize::from(app.prefs.layer_pick_nesting).min(2)].1,
        ),
        ("VIEWPORTS", value) => {
            if freeze {
                app.prefs.layfrz_all_viewports = value == "ALL";
            } else {
                app.prefs.layoff_current_viewport = value == "CURRENT";
            }
            app.persist_settings_if_changed();
            return super::layers::restart_layer_command(app, freeze, i);
        }
        ("NESTING", value) => {
            if let Some(at) = NESTING.iter().position(|(_, keyword)| *keyword == value) {
                app.prefs.layer_pick_nesting = at as u8;
                app.persist_settings_if_changed();
            }
            return super::layers::restart_layer_command(app, freeze, i);
        }
        _ if freeze => pick(
            "LAYFRZ SETTINGS",
            "LAYFRZ  Enter setting to change [Viewports/Block selection]:",
            vec![("Viewports", "VIEWPORTS"), ("Block selection", "NESTING")],
            "VIEWPORTS",
        ),
        _ => return None,
    };
    app.tabs[i].active_cmd = Some(Box::new(command));
    app.show_step(i);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(AppCommandPrefix { prefix: "LAYFRZ SETTINGS", start: start_layer_settings });
inventory::submit!(AppCommandPrefix { prefix: "LAYOFF SETTINGS VIEWPORTS", start: start_layer_settings });
inventory::submit!(AppCommandPrefix { prefix: "LAYOFF SETTINGS NESTING", start: start_layer_settings });
inventory::submit!(AppCommandPrefix { prefix: "LAYOFF MODE VIEWPORTS", start: start_layer_settings });
inventory::submit!(AppCommandPrefix { prefix: "LAYOFF MODE NESTING", start: start_layer_settings });
