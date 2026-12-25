//! SURFACEOFFSET: a TIN surface offset up or down, all of it or inside
//! closed boundaries.
//! Each boundary at each offset is a new surface (or all boundaries are the
//! parts of one): the source's own triangles, cut exactly along the
//! boundary (`ocs_tin::clip_surface`) and moved vertically. The source stays
//! as it is.
//!
//! Bare, the command opens its panel; with options
//! (`crate::modules::civil::surface_offset`) it runs as typed.

use document::classes::aec::civil as c3d;
use document::{EntityType, Handle};
use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::surface_offset::{cut, is_outline, is_surface, parse, OffsetPickCommand, Pick, Request, NAME, PICKED};
use crate::scene::ChangeKind;
use crate::ui::window::surface_offset::{State, SurfaceOffsetMsg};

/// The most names (or refusals) the report lists.
const LISTED: usize = 20;

/// Up to [`LISTED`] of `items`, and how many more.
fn listed(items: &[String]) -> String {
    let mut text = items.iter().take(LISTED).cloned().collect::<Vec<_>>().join(", ");
    if items.len() > LISTED {
        text.push_str(&format!(", ... (+{})", items.len() - LISTED));
    }
    text
}

impl OpenCADStudio {
    /// Makes the surfaces `request` asks for of surface `source`, as one
    /// undo step, and says what was made. A boundary that cannot be cut is
    /// left out and named; an error when none can.
    pub(in crate::app) fn offset_surface(&mut self, i: usize, source: Handle, request: &Request) -> Result<String, String> {
        let doc = &self.tabs[i].scene.session.document;
        let layer = request.layer.clone().unwrap_or_else(|| self.tabs[i].active_layer.clone());
        if doc.layers.get(&layer).is_none() {
            return Err(crate::tf!("no layer named \"{}\".", layer).into_owned());
        }
        let mut taken: Vec<String> = super::surfaces::surfaces(doc).into_iter().map(|(n, _)| n).collect();
        let source_name = crate::scene::composite_surface::surface_name(doc, source);
        let given = request.name.as_deref().map(str::trim).filter(|n| !n.is_empty());
        let single = (request.one || request.boundaries.len() <= 1) && request.offsets.len() == 1;
        if let Some(name) = given.filter(|n| single && taken.iter().any(|t| t.eq_ignore_ascii_case(n))) {
            return Err(crate::tf!("a surface named \"{}\" already exists.", name).into_owned());
        }
        // Worked out before the undo snapshot, so a refusal leaves no empty
        // undo step.
        let (clips, mut refused) = cut(doc, source, request)?;
        if clips.is_empty() {
            return Err(crate::tf!("Not made: {}.", listed(&refused)).into_owned());
        }
        self.push_undo_snapshot(i, NAME);
        let doc = &mut self.tabs[i].scene.session.document;
        let (mut changes, mut made, mut short) = (Vec::new(), Vec::new(), Vec::new());
        let area = |a: f64| crate::entities::common::format_area(a);
        for (h, clip) in &clips {
            let hidden: Vec<bool> = clip.tin.drawn.iter().map(|d| !d).collect();
            let mut any = false;
            for offset in &request.offsets {
                let base = match given {
                    Some(name) if request.offsets.len() == 1 => name.to_string(),
                    Some(name) => format!("{name} {offset:+}"),
                    None => format!("{source_name} {offset:+}"),
                };
                let name = if (request.boundaries.len() > 1 && !request.one) || taken.iter().any(|t| t.eq_ignore_ascii_case(&base)) { super::surfaces::numbered(&base, &taken) } else { base };
                let vertices: Vec<_> = clip.tin.vertices.iter().map(|p| document::types::Vector3::new(p.x, p.y, p.z + offset)).collect();
                match c3d::add_tin_surface_from_triangles(doc, &name, &vertices, &clip.tin.triangles, &hidden, Some(&layer)) {
                    Ok(new) => {
                        changes.push((new, ChangeKind::Added));
                        made.push(format!("\"{name}\" ({})", area(clip.area)));
                        taken.push(name);
                        any = true;
                    }
                    Err(e) => refused.push(format!("{h} {offset:+} ({e})")),
                }
            }
            // The square drawing units a surface edge may miss by rounding.
            if any && clip.wanted - clip.area > 1e-6 * clip.wanted {
                short.push(format!("{h} ({} / {})", area(clip.area), area(clip.wanted)));
            }
        }
        if changes.is_empty() {
            self.discard_last_undo_entry(i);
            return Err(crate::tf!("Not made: {}.", listed(&refused)).into_owned());
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_entities(&changes);
        let mut message = crate::tf!("{} surface(s) made from \"{}\": {}.", made.len(), source_name, listed(&made)).into_owned();
        if !short.is_empty() {
            message.push(' ');
            message.push_str(&crate::tf!("The surface does not reach all of the boundary: {}.", listed(&short)));
        }
        if !refused.is_empty() {
            message.push(' ');
            message.push_str(&crate::tf!("Not made: {}.", listed(&refused)));
        }
        Ok(message)
    }
}

/// The drawing's surfaces as the panel lists them: by name, and by handle
/// too where two have one name.
fn listed_surfaces(doc: &document::Document) -> Vec<(String, u64)> {
    let all = super::surfaces::surfaces(doc);
    let twice = |name: &str| all.iter().filter(|(n, _)| n == name).count() > 1;
    all.iter().map(|(n, h)| (if twice(n) { format!("{n} [{h:X}]") } else { n.clone() }, *h)).collect()
}

impl OpenCADStudio {
    /// Opens the panel, with what is selected filled in: a surface and
    /// closed outlines.
    fn open_surface_offset(&mut self, i: usize) {
        let doc = &self.tabs[i].scene.session.document;
        let surfaces = listed_surfaces(doc);
        if surfaces.is_empty() {
            self.command_line.push_error(&crate::tr!("surface-tools", "no-surfaces"));
            return;
        }
        let mut layers: Vec<String> = doc.layers.iter().map(|l| l.name.clone()).collect();
        layers.sort_by_key(|n| n.to_lowercase());
        let selected = |keeps: fn(&EntityType) -> bool| -> Vec<u64> {
            let set = &self.tabs[i].scene.session.selection_set.selected;
            set.iter().filter(|h| doc.get_entity(**h).is_some_and(keeps)).map(|h| h.value()).collect()
        };
        let only = (surfaces.len() == 1).then(|| surfaces[0].1);
        let source = selected(is_surface).first().copied().or(only).and_then(|h| surfaces.iter().position(|s| s.1 == h));
        let mut boundaries = selected(is_outline);
        boundaries.sort_unstable();
        self.dialogs.surface_offset_dialog = Some(State { surfaces, source, layers, layer: self.tabs[i].active_layer.clone(), boundaries, ..State::default() });
        self.active_modal = Some(crate::app::ModalKind::SurfaceOffset);
    }

    /// A field or button of the panel.
    pub(in crate::app) fn update_surface_offset(&mut self, msg: SurfaceOffsetMsg) -> Task<Message> {
        use crate::command::CadCommand;
        let i = self.active_tab;
        let pick = match &msg {
            SurfaceOffsetMsg::PickSurface => Pick::Surface,
            SurfaceOffsetMsg::PickBoundaries => Pick::Boundaries,
            SurfaceOffsetMsg::PickExcept => Pick::Except,
            SurfaceOffsetMsg::Apply => {
                let request = self.dialogs.surface_offset_dialog.as_ref().and_then(|s| s.request());
                if let Some((source, request)) = request {
                    let made = self.offset_surface(i, Handle::new(source), &request);
                    match &made {
                        Ok(message) => self.command_line.push_info(message),
                        Err(e) => self.command_line.push_error(&format!("{NAME}: {e}")),
                    }
                    let surfaces = listed_surfaces(&self.tabs[i].scene.session.document);
                    if let Some(state) = &mut self.dialogs.surface_offset_dialog {
                        state.source = surfaces.iter().position(|s| s.1 == source);
                        state.surfaces = surfaces;
                        state.applied(made);
                    }
                }
                return Task::none();
            }
            _ => {
                if let Some(state) = &mut self.dialogs.surface_offset_dialog {
                    state.update(msg);
                }
                return Task::none();
            }
        };
        // The panel steps aside and comes back with what was picked.
        self.active_modal = None;
        self.tabs[i].scene.session.deselect_all();
        let c = OffsetPickCommand::new(pick);
        self.command_line.push_info(&c.prompt());
        self.tabs[i].active_cmd = Some(Box::new(c));
        Task::none()
    }

    fn surface_offset_picked(&mut self, args: &str) {
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        self.tabs[i].scene.session.deselect_all();
        let mut words = args.split_whitespace();
        let key = words.next();
        let handles: Vec<u64> = words.filter_map(|w| u64::from_str_radix(w, 16).ok()).collect();
        let Some(state) = &mut self.dialogs.surface_offset_dialog else { return };
        // Enter with nothing picked keeps the surface and the boundaries,
        // and empties the areas left out.
        match key {
            Some("SURFACE") => {
                if let Some(k) = handles.first().and_then(|h| state.surfaces.iter().position(|s| s.1 == *h)) {
                    state.source = Some(k);
                }
            }
            Some("BOUNDARY") if !handles.is_empty() => state.boundaries = handles,
            Some("EXCEPT") => state.except = handles,
            _ => {}
        }
        state.made &= key.is_none();
        self.active_modal = Some(crate::app::ModalKind::SurfaceOffset);
    }
}

fn start_surface_offset_picked(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.surface_offset_picked(&command_text[PICKED.len()..]);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: PICKED,
    start: start_surface_offset_picked,
});

fn start_surface_offset(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if command_text.split_whitespace().nth(1).is_none() {
        app.open_surface_offset(i);
        return Some(Task::none());
    }
    let made = parse(command_text).and_then(|request| {
        let doc = &app.tabs[i].scene.session.document;
        let source = super::surfaces::surfaces(doc)
            .into_iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(&request.surface))
            .map(|(_, h)| Handle::new(h))
            .ok_or_else(|| crate::tf!("no surface named \"{}\".", request.surface).into_owned())?;
        app.offset_surface(i, source, &request)
    });
    match made {
        Ok(message) => app.command_line.push_info(&message),
        Err(e) => app.command_line.push_error(&format!("{NAME}: {e}")),
    }
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_surface_offset,
});

inventory::submit!(crate::command::CommandRegistration {
    names: &["SURFACEOFFSET"]
});

#[cfg(test)]
#[path = "surface_offset_tests.rs"]
mod tests;
