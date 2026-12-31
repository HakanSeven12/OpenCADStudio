//! XLIST, MATCHCELL, SPACETRANS and BREAKLINE's start.

use super::*;
use crate::command::result::HostRequest;
use crate::command::{CadCommand, CmdResult, EntityPickOptions, PickInjection};
use document::Handle;
use glam::DVec3;

// ── XLIST: what a part inside a block or a reference is ────────

/// The part of the drawing a click hit.
#[derive(Default)]
struct XlistCommand {
    object: Handle,
    /// The layer that shows it.
    layer: Option<String>,
}

impl CadCommand for XlistCommand {
    fn name(&self) -> &'static str {
        "XLIST"
    }

    fn prompt(&self) -> String {
        crate::t!("XLIST  Select nested xref or block object to list:").into_owned()
    }

    fn needs_entity_pick(&self) -> bool {
        true
    }

    fn on_entity_pick(&mut self, handle: Handle, at: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        let layer = self.layer.take().filter(|_| handle == self.object).unwrap_or_default();
        CmdResult::Dispatch(format!("_XLISTPICK {} {} {} {} {layer}", handle.value(), at.x, at.y, at.z))
    }

    fn on_point(&mut self, _point: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn pick_injection(&self) -> Option<&dyn PickInjection> {
        Some(self)
    }
    fn pick_injection_mut(&mut self) -> Option<&mut dyn PickInjection> {
        Some(self)
    }
    fn entity_pick_options(&self) -> Option<&dyn EntityPickOptions> {
        Some(self)
    }
    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn EntityPickOptions> {
        Some(self)
    }
}

impl PickInjection for XlistCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }
    fn inject_picked_entity(&mut self, entity: document::EntityType) {
        self.object = entity.common().handle;
        self.layer = None;
    }
    fn inject_picked_layer(&mut self, layer: &str) {
        self.layer = Some(layer.to_string());
    }
}

impl EntityPickOptions for XlistCommand {
    fn entity_pick_includes_fills(&self) -> bool {
        true
    }
    fn entity_pick_highlights_hover(&self) -> bool {
        true
    }
}

fn start_xlist(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let command = XlistCommand::default();
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(Task::batch([app.command_interaction_index_task(), app.finish_dispatch(command_text)]))
}

inventory::submit!(AppCommandStart::new(&["XLIST"], start_xlist));

/// The report of XLIST: `_XLISTPICK <object> <x> <y> <z> <layer shown on>`.
fn start_xlist_pick(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let mut words = command_text["_XLISTPICK ".len()..].splitn(5, ' ');
    let object = Handle::new(words.next().and_then(|w| w.parse().ok()).unwrap_or(0));
    let mut number = || words.next().and_then(|w| w.parse::<f64>().ok()).unwrap_or(0.0);
    let point = DVec3::new(number(), number(), number());
    let shown_on = words.next().unwrap_or("").trim();
    let document = &app.tabs[i].scene.session.document;
    let Some(outer) = document.get_entity(object) else {
        return Some(Task::none());
    };
    let reach = app.tabs[i].scene.camera_world_per_pixel().unwrap_or(0.0) * 5.0;
    let part = crate::modules::draw::modify::ncopy::NcopyCommand::part_at(document, outer, point, reach);
    let (entity, block) = match &part {
        Some((entity, block)) => (entity, Some(block.clone())),
        None => (outer, None),
    };
    let common = entity.common();
    let by_layer = document.layers.get(if shown_on.is_empty() { &common.layer } else { shown_on });
    let reference = match outer {
        document::EntityType::Insert(insert) => Some(insert.block_name.clone()),
        _ => None,
    };
    let color = {
        let label = crate::entities::common::color_label(common.color);
        match by_layer.filter(|_| common.color == document::types::Color::ByLayer) {
            Some(layer) => format!("{label} ({})", crate::entities::common::color_label(layer.color)),
            None => label,
        }
    };
    let linetype = match by_layer.filter(|_| common.linetype.is_empty() || common.linetype.eq_ignore_ascii_case("ByLayer")) {
        Some(layer) => format!("ByLayer ({})", layer.line_type),
        None => common.linetype.clone(),
    };
    let mut lines = vec![
        crate::tf!("Object: {}", crate::entities::traits::entity_type_name(entity)).into_owned(),
        crate::tf!("Layer: {}", common.layer).into_owned(),
    ];
    if !shown_on.is_empty() && !shown_on.eq_ignore_ascii_case(&common.layer) {
        lines.push(crate::tf!("Shown on layer: {shown_on}").into_owned());
    }
    lines.push(crate::tf!("Color: {color}").into_owned());
    lines.push(crate::tf!("Linetype: {linetype}").into_owned());
    match (block, reference) {
        (Some(block), Some(reference)) if !block.eq_ignore_ascii_case(&reference) => {
            lines.push(crate::tf!("Block name: {block}").into_owned());
            lines.push(crate::tf!("Inside: {reference}").into_owned());
        }
        (_, Some(reference)) => lines.push(crate::tf!("Block name: {reference}").into_owned()),
        _ => lines.push(crate::t!("The object is not in a block or an external reference.").into_owned()),
    }
    app.command_line.push_output(&lines.join("\n"));
    Some(app.finish_dispatch("XLIST"))
}

inventory::submit!(AppCommandPrefix { prefix: "_XLISTPICK ", start: start_xlist_pick });

// ── MATCHCELL: the format of one table cell onto others ────────

/// With a cell picked, straight to the destination cells; else the source
/// cell is asked for first.
fn start_matchcell(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.tabs[i].scene.session.selection_set.table_cells.is_some() {
        return Some(app.dispatch_command("_TCELLMATCH"));
    }
    let command = crate::modules::annotate::table_cmd::CellPointsCommand::new("MATCHCELL", vec!["Select source cell:"]);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(AppCommandStart::new(&["MATCHCELL"], start_matchcell));

fn start_matchcell_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let values: Vec<f64> = command_text.split_whitespace().skip(1).filter_map(|v| v.parse().ok()).collect();
    let &[x, y, z] = values.as_slice() else {
        return Some(Task::none());
    };
    let Some((table, cell)) = app.tabs[i].scene.table_cell_pick(DVec3::new(x, y, z), 0.0) else {
        app.command_line.push_error(crate::t!("MATCHCELL: no table cell there.").as_ref());
        return start_matchcell(app, "MATCHCELL", i);
    };
    app.tabs[i]
        .scene
        .select_table_cells(crate::scene::TableCellSelection { table, anchor: cell, end: cell });
    app.refresh_properties();
    Some(app.dispatch_command("_TCELLMATCH"))
}

inventory::submit!(AppCommandPrefix { prefix: "MATCHCELL ", start: start_matchcell_args });
inventory::submit!(crate::command::CommandRegistration { names: &["XLIST", "MATCHCELL", "SPACETRANS"] });

// ── SPACETRANS: a length on the sheet and in the model ─────────

/// Converts a length with the scale of a viewport: from paper to model space
/// inside a viewport, from model to paper space on the sheet.
struct SpaceTransCommand {
    /// The viewports of the sheet to choose from, with their scales.
    viewports: Vec<(Handle, f64)>,
    /// Paper units for one model unit, once the viewport is known.
    scale: Option<f64>,
    /// The typed length is one on the sheet.
    from_paper: bool,
}

impl CadCommand for SpaceTransCommand {
    fn name(&self) -> &'static str {
        "SPACETRANS"
    }

    fn prompt(&self) -> String {
        match (self.scale, self.from_paper) {
            (None, _) => crate::t!("SPACETRANS  Select a viewport:"),
            (_, true) => crate::t!("SPACETRANS  Specify paper space distance <1>:"),
            (_, false) => crate::t!("SPACETRANS  Specify model space distance <1>:"),
        }
        .into_owned()
    }

    fn needs_entity_pick(&self) -> bool {
        self.scale.is_none()
    }

    fn on_entity_pick(&mut self, handle: Handle, _point: DVec3) -> CmdResult {
        self.scale = self.viewports.iter().find(|(viewport, _)| *viewport == handle).map(|(_, scale)| *scale);
        if self.scale.is_none() {
            return CmdResult::ReportError(crate::t!("SPACETRANS: that object is not a viewport.").into_owned());
        }
        CmdResult::NeedPoint
    }

    fn wants_text_input(&self) -> bool {
        self.scale.is_some()
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let scale = self.scale?;
        let Some(length) = crate::entities::common::parse_typed_length(text) else {
            return Some(CmdResult::ReportError(crate::t!("Not a numeric value").into_owned()));
        };
        let other = if self.from_paper { length / scale } else { length * scale };
        Some(CmdResult::Request(HostRequest::ReturnLength(other)))
    }

    fn on_point(&mut self, _point: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        if self.scale.is_none() {
            return CmdResult::Cancel;
        }
        self.on_text_input("1").unwrap_or(CmdResult::Cancel)
    }
}

fn start_spacetrans(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let scene = &app.tabs[i].scene;
    let active = app.layout_viewport(i);
    let viewports: Vec<(Handle, f64)> = scene
        .layout_viewport_handles()
        .into_iter()
        .filter_map(|handle| Some((handle, scene.viewport_effective_scale(handle)?)))
        .filter(|(_, scale)| scale.is_finite() && *scale > 0.0)
        .collect();
    if scene.session.current_layout == "Model" || viewports.is_empty() {
        app.command_line
            .push_error(crate::t!("SPACETRANS: switch to a layout with a viewport first.").as_ref());
        return Some(Task::none());
    }
    let scale = match (active, viewports.as_slice()) {
        (Some(active), all) => all.iter().find(|(handle, _)| *handle == active).map(|(_, scale)| *scale),
        (None, [(_, only)]) => Some(*only),
        _ => None,
    };
    let command = SpaceTransCommand { viewports, scale, from_paper: active.is_some() };
    app.command_line.push_info(&command.prompt());
    app.command_line.set_step_options(Vec::new());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(AppCommandStart::new(&["SPACETRANS"], start_spacetrans));

impl OpenCADStudio {
    /// SPACETRANS is done: the length answers the prompt of the command it
    /// ran inside, or is printed.
    pub(in crate::app) fn return_length(&mut self, length: f64) -> Task<Message> {
        let i = self.active_tab;
        let inside = self.tabs[i].suspended_cmd.is_some();
        let shown = crate::entities::prompt_values::length(length);
        self.command_line.push_output(&shown);
        self.tabs[i].active_cmd = None;
        self.command_line.set_step_options(Vec::new());
        if !inside {
            return Task::none();
        }
        self.resume_transparent_parent(i);
        // Rounded only by what a drawing length can hold.
        self.feed_active_cmd(&format!("{length}"))
    }
}

// ── BREAKLINE: the sizes the current dimension style suggests ──

fn start_breakline(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let scene = &app.tabs[i].scene;
    let document = &scene.session.document;
    let anno = scene.display_settings.annotation_scale as f64;
    let sizes = document.dim_styles.get(&document.header.current_dimstyle_name).map(|style| {
        let scale = crate::entities::dimension::dimension_style_scale(style, anno);
        (2.0 * style.dimtxt * scale, style.dimexe * scale)
    });
    let (size, extension) = sizes.filter(|(size, _)| *size > 0.0).unwrap_or((5.0, 1.25));
    let command = crate::modules::draw::draw::breakline::BreaklineCommand::new(size, extension);
    app.command_line.push_info(&command.prompt());
    app.command_line.set_step_options(command.options());
    app.tabs[i].active_cmd = Some(Box::new(command));
    app.push_ucs_to_cmd(i);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(AppCommandStart::new(&["BREAKLINE"], start_breakline));
