//! Saved layer states: LAYERSTATE, its .las files and restoring one.

use super::*;

/// Sets the properties in `mask` on the drawing's layers as the state `name`
/// has them; how many layers it found.
fn restore_layer_properties(
    document: &mut document::Document,
    name: &str,
    mask: document::layer_state::LayerStateMask,
) -> usize {
    use document::layer_state::LayerStateMask as Mask;
    let Some(state) = document.layer_state(name) else {
        return 0;
    };
    let mut restored = 0;
    for saved in &state.layers {
        let layer_name = if !saved.layer_handle.is_null() {
            document
                .layers
                .iter()
                .find(|layer| layer.handle == saved.layer_handle)
                .map(|layer| layer.name.clone())
        } else {
            None
        }
        .unwrap_or_else(|| saved.layer_name.clone());
        let Some(layer) = document.layers.get_mut(&layer_name) else {
            continue;
        };
        if mask.contains(Mask::ON) {
            layer.flags.off = saved.off;
        }
        if mask.contains(Mask::FROZEN) {
            layer.flags.frozen = saved.frozen;
        }
        if mask.contains(Mask::LOCKED) {
            layer.flags.locked = saved.locked;
        }
        if mask.contains(Mask::PLOT) {
            layer.is_plottable = saved.plottable;
        }
        if mask.contains(Mask::NEW_VIEWPORT) {
            layer.flags.frozen_in_new_viewport = saved.new_viewport_frozen;
        }
        if mask.contains(Mask::COLOR) {
            layer.color = saved.color;
            layer.color_name.clone_from(&saved.color_name);
            layer.book_name.clone_from(&saved.book_name);
        }
        if mask.contains(Mask::LINE_TYPE) && !saved.line_type.is_empty() {
            layer.line_type.clone_from(&saved.line_type);
        }
        if mask.contains(Mask::LINE_WEIGHT) {
            layer.line_weight = saved.line_weight;
        }
        if mask.contains(Mask::PLOT_STYLE) {
            layer.plot_style.clone_from(&saved.plot_style);
        }
        if mask.contains(Mask::TRANSPARENCY) {
            if let Some(transparency) = saved.transparency {
                layer.transparency = transparency;
            }
        }
        restored += 1;
    }
    if mask.contains(Mask::CURRENT_VIEWPORT) {
        if let Some((handle, name)) = document
            .layers
            .get(&state.current_layer)
            .map(|layer| (layer.handle, layer.name.clone()))
        {
            document.header.current_layer_handle = handle;
            document.header.current_layer_name = name;
        }
    }
    restored
}

/// What the saved layer sets as overrides of the viewport.
fn layer_state_overrides(
    document: &document::Document,
    viewport: document::Handle,
    layer: &document::tables::Layer,
    saved: &document::layer_state::LayerStateLayer,
    mask: document::layer_state::LayerStateMask,
    line_type: Option<document::Handle>,
) -> Vec<(document::objects::KnownXRecordKind, document::objects::XRecordValue)> {
    use document::layer_state::LayerStateMask as Mask;
    use document::objects::{KnownXRecordKind as Kind, XRecordValue as Value};
    // (kind, saved value, whether it differs from the layer's own)
    let mut overrides: Vec<(Kind, Option<Value>, bool)> = Vec::new();
    if mask.contains(Mask::COLOR) {
        let packed =
            crate::scene::view::render::pack_layer_override_color(&saved.color);
        overrides.push((
            Kind::LayerViewportColorOverride,
            packed.map(Value::Int32),
            saved.color != layer.color,
        ));
    }
    if mask.contains(Mask::LINE_TYPE) {
        overrides.push((
            Kind::LayerViewportLinetypeOverride,
            line_type.map(Value::Handle),
            !saved.line_type.eq_ignore_ascii_case(&layer.line_type),
        ));
    }
    if mask.contains(Mask::LINE_WEIGHT) {
        overrides.push((
            Kind::LayerViewportLineweightOverride,
            Some(Value::Int32(saved.line_weight.value() as i32)),
            saved.line_weight != layer.line_weight,
        ));
    }
    if let (true, Some(transparency)) =
        (mask.contains(Mask::TRANSPARENCY), saved.transparency)
    {
        // The opacity byte under the "by alpha" method, as the format packs it.
        let packed = 0x0200_0000u32 | (255 - transparency.alpha()) as u32;
        overrides.push((
            Kind::LayerViewportAlphaOverride,
            Some(Value::Int32(packed as i32)),
            transparency != layer.transparency,
        ));
    }
    // An override is written where the state differs from the layer,
    // and where one already exists for this viewport, so it cannot
    // keep an older value.
    overrides
        .into_iter()
        .filter_map(|(kind, value, differs)| {
            let existing = document
                .layer_viewport_overrides(layer.handle, kind)
                .iter()
                .any(|(handle, _)| *handle == viewport);
            value
                .filter(|_| differs || existing)
                .map(|value| (kind, value))
        })
        .collect()
}

/// Parse the optional property filter of `-LAYERSTATE RESTORE <name> <filter>`.
/// `None` means "every property the state captured".
fn parse_layer_state_filter(
    text: &str,
) -> Result<Option<document::layer_state::LayerStateMask>, String> {
    use document::layer_state::LayerStateMask as Mask;
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let mut mask = Mask::NONE;
    for token in text.split(|c: char| c == ',' || c.is_whitespace()) {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        let bit = match token.to_ascii_uppercase().as_str() {
            "ALL" => return Ok(None),
            "ON" | "OFF" => Mask::ON,
            "FROZEN" | "FREEZE" => Mask::FROZEN,
            "LOCKED" | "LOCK" => Mask::LOCKED,
            "PLOT" | "PLOTTABLE" => Mask::PLOT,
            "NEWVIEWPORT" | "NEWVP" => Mask::NEW_VIEWPORT,
            "COLOR" | "COLOUR" => Mask::COLOR,
            "LINETYPE" | "LTYPE" => Mask::LINE_TYPE,
            "LINEWEIGHT" | "LWEIGHT" => Mask::LINE_WEIGHT,
            "PLOTSTYLE" => Mask::PLOT_STYLE,
            "TRANSPARENCY" | "ALPHA" => Mask::TRANSPARENCY,
            "CURRENT" | "CURRENTLAYER" => Mask::CURRENT_VIEWPORT,
            other => {
                return Err(crate::tf!(
                    "LAYERSTATE: unknown restore property '{other}' (use ON, FROZEN, LOCKED, COLOR, LINETYPE, LINEWEIGHT, PLOT, PLOTSTYLE, TRANSPARENCY or ALL)."
                )
                .to_string())
            }
        };
        mask |= bit;
    }
    Ok(if mask == Mask::NONE { None } else { Some(mask) })
}

fn las_text(value: &str) -> String {
    value.replace(['\t', '\n', '\r'], " ")
}

fn las_color(color: document::types::Color) -> String {
    use document::types::Color;
    match color {
        Color::ByLayer => "bylayer".to_string(),
        Color::ByBlock => "byblock".to_string(),
        Color::None => "none".to_string(),
        Color::Index(index) => format!("index:{index}"),
        Color::Rgb { r, g, b } => format!("rgb:{r},{g},{b}"),
    }
}

fn las_parse_color(text: &str) -> document::types::Color {
    use document::types::Color;
    if let Some(rest) = text.strip_prefix("index:") {
        return rest
            .parse::<u8>()
            .map(Color::Index)
            .unwrap_or(Color::Index(7));
    }
    if let Some(rest) = text.strip_prefix("rgb:") {
        let parts: Vec<&str> = rest.split(',').collect();
        if parts.len() == 3 {
            if let (Ok(r), Ok(g), Ok(b)) = (
                parts[0].parse::<u8>(),
                parts[1].parse::<u8>(),
                parts[2].parse::<u8>(),
            ) {
                return Color::Rgb { r, g, b };
            }
        }
    }
    match text {
        "bylayer" => Color::ByLayer,
        "byblock" => Color::ByBlock,
        "none" => Color::None,
        _ => Color::Index(7),
    }
}

fn las_alpha(transparency: Option<document::types::Transparency>) -> String {
    use document::types::Transparency;
    match transparency {
        Some(Transparency::ByLayer) => "bylayer".to_string(),
        Some(Transparency::ByBlock) => "byblock".to_string(),
        Some(Transparency::Explicit(alpha)) => format!("explicit:{alpha}"),
        None => "byblock".to_string(),
    }
}

fn las_parse_alpha(text: &str) -> Option<document::types::Transparency> {
    use document::types::Transparency;
    if let Some(rest) = text.strip_prefix("explicit:") {
        return rest.parse::<u8>().ok().map(Transparency::Explicit);
    }
    match text {
        "bylayer" => Some(Transparency::ByLayer),
        "byblock" => Some(Transparency::ByBlock),
        _ => None,
    }
}

/// Write a layer state as the line-oriented `.las` interchange text. Every
/// property the state captured round-trips, including the current layer.
fn layer_state_to_las(state: &document::layer_state::LayerState) -> String {
    let mut out = String::from("OCSLAS\t1\n");
    out.push_str(&format!("NAME\t{}\n", las_text(&state.name)));
    out.push_str(&format!("DESC\t{}\n", las_text(&state.description)));
    out.push_str(&format!("MASK\t{}\n", state.mask.bits()));
    out.push_str(&format!("CURRENT\t{}\n", las_text(&state.current_layer)));
    for layer in &state.layers {
        out.push_str(&format!(
            "LAYER\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            las_text(&layer.layer_name),
            u8::from(layer.off),
            u8::from(layer.frozen),
            u8::from(layer.locked),
            u8::from(layer.plottable),
            u8::from(layer.new_viewport_frozen),
            las_color(layer.color),
            las_text(&layer.line_type),
            layer.line_weight.value(),
            las_text(&layer.plot_style),
            las_alpha(layer.transparency),
        ));
    }
    out.push_str("END\n");
    out
}

pub(in crate::app::commands) fn layer_state_from_las(
    text: &str,
) -> Result<document::layer_state::LayerState, String> {
    use document::layer_state::{LayerState, LayerStateLayer, LayerStateMask};
    let mut state = LayerState {
        name: String::new(),
        description: String::new(),
        mask: LayerStateMask::SUPPORTED,
        hidden: false,
        current_layer: "0".to_string(),
        layers: Vec::new(),
    };
    for line in text.lines() {
        let mut fields = line.split('\t');
        match fields.next().unwrap_or("") {
            "NAME" => state.name = fields.next().unwrap_or("").to_string(),
            "DESC" => state.description = fields.next().unwrap_or("").to_string(),
            "MASK" => {
                if let Some(bits) = fields.next().and_then(|value| value.parse::<u32>().ok()) {
                    state.mask = LayerStateMask::from_bits(bits);
                }
            }
            "CURRENT" => {
                state.current_layer = fields.next().unwrap_or("0").to_string();
            }
            "LAYER" => {
                let values: Vec<&str> = fields.collect();
                if values.len() < 10 {
                    continue;
                }
                state.layers.push(LayerStateLayer {
                    layer_handle: document::types::Handle::NULL,
                    layer_name: values[0].to_string(),
                    off: values[1] == "1",
                    frozen: values[2] == "1",
                    locked: values[3] == "1",
                    plottable: values[4] == "1",
                    new_viewport_frozen: values[5] == "1",
                    color: las_parse_color(values[6]),
                    color_name: None,
                    book_name: None,
                    line_type: values[7].to_string(),
                    line_weight: values[8]
                        .parse::<i16>()
                        .map(document::types::LineWeight::from_value)
                        .unwrap_or_default(),
                    plot_style: values[9].to_string(),
                    transparency: values.get(10).and_then(|value| las_parse_alpha(value)),
                });
            }
            _ => {}
        }
    }
    if state.name.is_empty() {
        return Err(crate::t!("LAYERSTATE: the file holds no named layer state.").to_string());
    }
    Ok(state)
}

pub(super) fn start_layerstate_any_case(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let line = cmd.trim_start_matches('-');
    let rest = line
        .trim_start_matches("LAYERSTATE")
        .trim_start_matches("LMAN")
        .trim_start_matches("LAS")
        .trim();
    let mut parts = rest.splitn(2, char::is_whitespace);
    let sub = parts.next().unwrap_or("").to_uppercase();
    let arg_text = parts.next().unwrap_or("").trim();
    let (arg, tail) = match arg_text.split_once(char::is_whitespace) {
        Some((head, tail)) => (head, tail.trim()),
        None => (arg_text, ""),
    };
    match sub.as_str() {
        "" | "?" | "LIST" => {
            let states = app.tabs[i].scene.session.document.layer_states();
            if states.is_empty() {
                app.command_line.push_info(
                    crate::t!(
                        "LAYERSTATE: no saved states. Use LAYERSTATE SAVE <name>."
                    )
                    .as_ref(),
                );
            } else {
                let mut names: Vec<&str> =
                    states.iter().map(|state| state.name.as_str()).collect();
                names.sort_unstable();
                app.command_line.push_output(
                    crate::tf!("Saved layer states: {}", names.join(", ")).as_ref(),
                );
            }
        }
        "SAVE" | "S" => {
            save_layer_state(app, i, arg);
        }
        "RESTORE" | "R" => {
            restore_layer_state(app, i, arg, tail);
        }
        "RENAME" | "REN" => {
            rename_layer_state(app, i, arg, tail);
        }
        "DELETE" | "D" => {
            if arg.is_empty() {
                app.command_line
                    .push_error(crate::t!("Usage: LAYERSTATE DELETE <name>").as_ref());
            } else if app.tabs[i].scene.session.document.layer_state(arg).is_none() {
                app.command_line.push_error(
                    crate::tf!("LAYERSTATE: no saved state named \"{arg}\".").as_ref(),
                );
            } else {
                app.push_undo_snapshot(i, "LAYERSTATE DELETE");
                app.tabs[i].scene.session.document.delete_layer_state(arg);
                app.tabs[i].dirty = true;
                app.command_line
                    .push_output(crate::tf!("LAYERSTATE: deleted \"{arg}\".").as_ref());
            }
        }
        "EXPORT" | "E" => {
            let path_text = tail.trim().trim_matches('"');
            if arg.is_empty() || path_text.is_empty() {
                app.command_line.push_error(
                    crate::t!("Usage: LAYERSTATE EXPORT <name> <file.las>").as_ref(),
                );
            } else {
                match app.tabs[i].scene.session.document.layer_state(arg) {
                    Some(state) => {
                        match std::fs::write(path_text, layer_state_to_las(&state)) {
                            Ok(()) => app.command_line.push_output(
                                crate::tf!(
                                    "LAYERSTATE: exported \"{arg}\" to {path_text}."
                                )
                                .as_ref(),
                            ),
                            Err(error) => app
                                .command_line
                                .push_error(crate::tf!("LAYERSTATE: {error}").as_ref()),
                        }
                    }
                    None => app.command_line.push_error(
                        crate::tf!("LAYERSTATE: no saved state named \"{arg}\".")
                            .as_ref(),
                    ),
                }
            }
        }
        "IMPORT" | "I" => {
            let path_text = arg_text.trim().trim_matches('"');
            if path_text.is_empty() {
                app.command_line.push_error(
                    crate::t!("Usage: LAYERSTATE IMPORT <file.las>").as_ref(),
                );
            } else {
                use crate::app::commands::layer_file_reads::{LayerFileJob, LayerFiles};
                return Some(app.read_layer_files(
                    i,
                    LayerFileJob::LayerStateImport,
                    LayerFiles {
                        layer_state: Some(path_text.into()),
                        ..LayerFiles::default()
                    },
                ));
            }
        }
        _ => {
            app.command_line.push_error(
                crate::t!(
                    "Usage: LAYERSTATE SAVE|RESTORE|RENAME|DELETE|EXPORT|IMPORT <name> | ? (list)"
                )
                .as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

/// LAYERSTATE SAVE <name>.
fn save_layer_state(app: &mut OpenCADStudio, i: usize, arg: &str) {
    if arg.is_empty() {
        app.command_line
            .push_error(crate::t!("Usage: LAYERSTATE SAVE <name>").as_ref());
    } else {
        let description = app.tabs[i]
            .scene
            .session.document
            .layer_state(arg)
            .map(|state| state.description)
            .unwrap_or_default();
        app.push_undo_snapshot(i, "LAYERSTATE SAVE");
        app.tabs[i]
            .scene
            .session.document
            .capture_layer_state(arg, description);
        app.tabs[i].dirty = true;
        app.command_line
            .push_output(crate::tf!("LAYERSTATE: saved \"{arg}\".").as_ref());
    }
}

/// LAYERSTATE RESTORE <name> [filter].
fn restore_layer_state(app: &mut OpenCADStudio, i: usize, arg: &str, tail: &str) {
    if arg.is_empty() {
        app.command_line.push_error(
            crate::t!("Usage: LAYERSTATE RESTORE <name> [filter]").as_ref(),
        );
    } else if app.tabs[i].scene.session.document.layer_state(arg).is_none() {
        app.command_line.push_error(
            crate::tf!("LAYERSTATE: no saved state named \"{arg}\".").as_ref(),
        );
    } else {
        let mask = match parse_layer_state_filter(tail) {
            Ok(mask) => mask,
            Err(error) => {
                app.command_line.push_error(&error);
                return;
            }
        };
        let names: Vec<String> = app.tabs[i]
            .scene
            .session.document
            .layers
            .iter()
            .map(|layer| layer.name.clone())
            .collect();
        app.push_undo_snapshot(i, "LAYERSTATE RESTORE");
        let n = app.restore_layer_state_filtered(i, arg, mask);
        app.tabs[i].active_layer = app.tabs[i]
            .scene
            .session.document
            .header
            .current_layer_name
            .clone();
        app.tabs[i].scene.invalidate_layer_dependencies(&names);
        app.tabs[i].dirty = true;
        app.refresh_layer_panel();
        let filtered = if mask.is_some() { " [filtered]" } else { "" };
        app.command_line.push_output(
            crate::tf!(
                "LAYERSTATE: restored \"{arg}\" ({n} layer(s)){filtered}."
            )
            .as_ref(),
        );
    }
}

/// LAYERSTATE RENAME <old> <new>.
fn rename_layer_state(app: &mut OpenCADStudio, i: usize, arg: &str, tail: &str) {
    let new_name = tail.trim_matches('"');
    if arg.is_empty() || new_name.is_empty() {
        app.command_line.push_error(
            crate::t!("Usage: LAYERSTATE RENAME <old> <new>").as_ref(),
        );
    } else if app.tabs[i].scene.session.document.layer_state(arg).is_none() {
        app.command_line.push_error(
            crate::tf!("LAYERSTATE: no saved state named \"{arg}\".").as_ref(),
        );
    } else if app.tabs[i].scene.session.document.layer_state(new_name).is_some() {
        app.command_line.push_error(
            crate::tf!(
                "LAYERSTATE: a state named \"{new_name}\" already exists."
            )
            .as_ref(),
        );
    } else {
        app.push_undo_snapshot(i, "LAYERSTATE RENAME");
        if app.tabs[i]
            .scene
            .session.document
            .rename_layer_state(arg, new_name)
        {
            app.tabs[i].dirty = true;
            app.command_line.push_output(
                crate::tf!("LAYERSTATE: renamed \"{arg}\" to \"{new_name}\".")
                    .as_ref(),
            );
        } else {
            app.command_line.push_error(
                crate::tf!("LAYERSTATE: could not rename \"{arg}\".").as_ref(),
            );
        }
    }
}

impl OpenCADStudio {
    /// Restore the saved layer state `name`, returning how many layers it
    /// touched. Inside a layout viewport the state applies to that viewport
    /// alone: its frozen layers become the viewport's freezes, and colour,
    /// linetype, lineweight and transparency become viewport overrides where
    /// they differ from the layer. Layers the state turns off are frozen in
    /// the viewport; lock and plot have no per-viewport form and apply to the
    /// drawing.
    pub(in crate::app) fn restore_layer_state_here(&mut self, i: usize, name: &str) -> usize {
        self.restore_layer_state_filtered(i, name, None)
    }

    /// Restore a named layer state, optionally limited to a property mask
    /// (`None` uses the properties the state itself captured). Inside a paper
    /// viewport the same properties become viewport overrides, so a state can
    /// drive one sheet without touching the others.
    pub(in crate::app) fn restore_layer_state_filtered(
        &mut self,
        i: usize,
        name: &str,
        only: Option<document::layer_state::LayerStateMask>,
    ) -> usize {
        use document::layer_state::LayerStateMask as Mask;
        use document::EntityType;
        let scene = &mut self.tabs[i].scene;
        // The active viewport, or else the viewports selected on the sheet:
        // a state picked with a viewport selected drives that viewport (#3673).
        let viewports: Vec<document::Handle> = if scene.session.current_layout == "Model" {
            Vec::new()
        } else if let Some(active) = scene.session.active_viewport.filter(|handle| {
            matches!(
                scene.session.document.get_entity(*handle),
                Some(EntityType::Viewport(_))
            )
        }) {
            vec![active]
        } else {
            scene
                .selected_entities()
                .into_iter()
                .filter(|(_, entity)| matches!(entity, EntityType::Viewport(_)))
                .map(|(handle, _)| handle)
                .collect()
        };
        let document = &mut scene.session.document;
        if viewports.is_empty() {
            let Some(mask) = only else {
                return document.restore_layer_state(name).unwrap_or(0);
            };
            return restore_layer_properties(document, name, mask);
        }
        let Some(state) = document.layer_state(name) else {
            return 0;
        };
        let mask = only.unwrap_or(state.mask);
        let mut restored = 0;
        for &viewport in &viewports {
            restored = 0;
            let (mut freeze, mut thaw) = (Vec::new(), Vec::new());
            for saved in &state.layers {
                let found = document
                    .layers
                    .iter()
                    .find(|layer| {
                        !saved.layer_handle.is_null() && layer.handle == saved.layer_handle
                    })
                    .or_else(|| document.layers.get(&saved.layer_name))
                    .map(|layer| layer.name.clone());
                let Some(layer_name) = found else {
                    continue;
                };
                let line_type_handle = document
                    .line_types
                    .iter()
                    .find(|line_type| line_type.name.eq_ignore_ascii_case(&saved.line_type))
                    .map(|line_type| line_type.handle);
                let Some(layer) = document.layers.get_mut(&layer_name) else {
                    continue;
                };
                restored += 1;
                if mask.contains(Mask::LOCKED) {
                    layer.flags.locked = saved.locked;
                }
                if mask.contains(Mask::PLOT) {
                    layer.is_plottable = saved.plottable;
                }
                if mask.contains(Mask::NEW_VIEWPORT) {
                    layer.flags.frozen_in_new_viewport = saved.new_viewport_frozen;
                }
                let layer = layer.clone();
                // On / off has no per-viewport form; a layer the state turns off
                // is frozen in this viewport instead, so other viewports keep
                // their own visibility.
                let (by_freeze, by_off) = (mask.contains(Mask::FROZEN), mask.contains(Mask::ON));
                if by_freeze || by_off {
                    let hidden = (by_freeze && saved.frozen) || (by_off && saved.off);
                    if hidden { &mut freeze } else { &mut thaw }.push(layer.handle);
                }
                let overrides = layer_state_overrides(document, viewport, &layer, saved, mask, line_type_handle);
                for (kind, value) in overrides {
                    document.set_layer_viewport_override(layer.handle, kind, viewport, value);
                }
            }
            if let Some(EntityType::Viewport(vp)) = document.get_entity_mut(viewport) {
                vp.frozen_layers.retain(|handle| !thaw.contains(handle));
                for handle in freeze {
                    if !vp.frozen_layers.contains(&handle) {
                        vp.frozen_layers.push(handle);
                    }
                }
            }
        }
        scene.bump_geometry();
        let doc_layers = self.tabs[i].scene.session.document.layers.clone();
        let vp_info = self.tabs[i].scene.viewport_list();
        self.tabs[i]
            .layers
            .sync_with_viewports(&doc_layers, vp_info);
        self.refresh_view_template_rows();
        restored
    }
}
