//! SURFACEELEVATIONS: colours a surface by elevation. The ranges are the
//! surface's own elevation analysis, kept in the drawing, and its style is
//! set to show them (#5111).
//!
//! Bare, the command opens its panel; with options
//! (`crate::modules::civil::surface_elevations`) it runs as typed.

use document::classes::aec::civil as c3d;
use document::types::Transparency;
use document::Handle;
use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::entities::civil as cv;
use crate::modules::civil::surface_elevations::{parse, ranges, Request, NAME};
use crate::ui::window::surface_elevations::{State, SurfaceElevationsMsg};

fn refusal(e: document::error::DxfError) -> String {
    match e {
        document::error::DxfError::Parse(message) => message,
        e => e.to_string(),
    }
}

/// The lowest and highest elevation of surface `h`.
fn limits(doc: &document::Document, h: Handle) -> Option<(f64, f64)> {
    let tin = cv::engine_tin(doc, h)?;
    let (low, high) = tin.drawn_triangles().iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, u), p| (l.min(p.z), u.max(p.z)));
    (low <= high).then_some((low, high))
}

impl OpenCADStudio {
    /// Gives surface `h` the ranges `request` asks for, as one undo step,
    /// and says what it has now.
    pub(in crate::app) fn colour_surface(&mut self, i: usize, h: Handle, request: &Request) -> Result<String, String> {
        let doc = &self.tabs[i].scene.session.document;
        let name = crate::scene::composite_surface::surface_name(doc, h);
        let wanted = if request.off {
            Vec::new()
        } else {
            let (low, high) = limits(doc, h).ok_or_else(|| crate::tf!("surface {} has no triangles", name).into_owned())?;
            ranges(request, low, high)?
        };
        let style = c3d::surface_style(doc, h).ok_or_else(|| crate::tf!("surface {} has no style", name).into_owned())?;
        self.push_undo_snapshot(i, NAME);
        let doc = &mut self.tabs[i].scene.session.document;
        let (user, now) = (super::parcels::user_name(), super::parcels::now_secs());
        // The style first: a surface that then refuses its ranges shows
        // nothing new with it.
        let result = (|| {
            if !request.off {
                c3d::set_surface_style_shown(doc, style, &[(cv::SURFACE_ELEVATIONS, true)], &user, now)?;
            }
            // Without colours a 3D view shows the triangles again.
            let true_height = if request.off { Some(false) } else { request.true_height };
            if let Some(on) = true_height.filter(|on| *on != c3d::surface_elevations_in_3d(doc, style)) {
                c3d::set_surface_elevations_in_3d(doc, style, on, &user, now)?;
            }
            cv::set_elevation_ranges(doc, h, &wanted)
        })();
        if result.is_ok() {
            if let (Some(percent), Some(e)) = (request.transparency, doc.get_entity_mut(h)) {
                e.common_mut().transparency = Transparency::Explicit((percent / 100.0 * 255.0).round() as u8);
            }
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
        result.map_err(refusal)?;
        Ok(match wanted.len() {
            0 => crate::tf!("Surface \"{}\" has no elevation colors now.", name),
            n => crate::tf!("Surface \"{}\": {} elevation ranges from {} to {}.", name, n, crate::entities::common::format_length(wanted[0].1), crate::entities::common::format_length(wanted[n - 1].2)),
        }
        .into_owned())
    }

    /// Opens the panel on the selected surface, or the only one.
    fn open_surface_elevations(&mut self, i: usize) {
        let doc = &self.tabs[i].scene.session.document;
        let surfaces = super::surfaces::surfaces(doc);
        if surfaces.is_empty() {
            self.command_line.push_error(&crate::tr!("surface-tools", "no-surfaces"));
            return;
        }
        let chosen = &self.tabs[i].scene.session.selection_set.selected;
        let source = surfaces.iter().position(|s| chosen.contains(&Handle::new(s.1))).or((surfaces.len() == 1).then_some(0));
        let limits = surfaces.iter().map(|s| limits(doc, Handle::new(s.1))).collect();
        let style = source.and_then(|k| c3d::surface_style(doc, Handle::new(surfaces[k].1)));
        let true_height = style.is_some_and(|s| c3d::surface_elevations_in_3d(doc, s));
        self.dialogs.surface_elevations_dialog = Some(State { surfaces, source, limits, true_height, ..State::default() });
        self.active_modal = Some(crate::app::ModalKind::SurfaceElevations);
    }

    /// A field or button of the panel.
    pub(in crate::app) fn update_surface_elevations(&mut self, msg: SurfaceElevationsMsg) -> Task<Message> {
        let Some(state) = &mut self.dialogs.surface_elevations_dialog else { return Task::none() };
        let off = matches!(msg, SurfaceElevationsMsg::Remove);
        if !off && !matches!(msg, SurfaceElevationsMsg::Apply) {
            state.update(msg);
            return Task::none();
        }
        let Some((h, mut request)) = state.request(off) else { return Task::none() };
        request.off = off;
        let done = self.colour_surface(self.active_tab, Handle::new(h), &request);
        match &done {
            Ok(message) => self.command_line.push_info(message),
            Err(e) => self.command_line.push_error(&format!("{NAME}: {e}")),
        }
        if let Some(state) = &mut self.dialogs.surface_elevations_dialog {
            state.said = Some(done);
        }
        Task::none()
    }
}

fn start_surface_elevations(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if command_text.split_whitespace().nth(1).is_none() {
        app.open_surface_elevations(i);
        return Some(Task::none());
    }
    let done = parse(command_text).and_then(|request| {
        let doc = &app.tabs[i].scene.session.document;
        let found = super::surfaces::surfaces(doc).into_iter().find(|(n, _)| n.eq_ignore_ascii_case(&request.surface));
        let (_, h) = found.ok_or_else(|| crate::tf!("no surface named \"{}\".", request.surface).into_owned())?;
        app.colour_surface(i, Handle::new(h), &request)
    });
    match done {
        Ok(message) => app.command_line.push_info(&message),
        Err(e) => app.command_line.push_error(&format!("{NAME}: {e}")),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_surface_elevations,
});

inventory::submit!(crate::command::CommandRegistration {
    names: &["SURFACEELEVATIONS"]
});

#[cfg(test)]
#[path = "surface_elevations_tests.rs"]
mod tests;
