//! SURFACEEXPLORER (#4772): opens the Surface Explorer pallet
//! (`crate::ui::window::surface_explorer`), the drawing's surfaces with
//! what each composite and difference is made of. Its list follows the
//! drawing tab in front and is made again when the drawing changes.
//!
//! A change to a composite's sources (order, remove, add, switch off or on)
//! is written as a CREATECOMPOSITESURFACE EDIT line and run as typed, so it
//! is one undo step, shows in the command history and a script can do the
//! same. The line names no layer, so the composite keeps its own.

use document::Handle;
use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::composite::{command_line, Request};
use crate::scene::composite_surface::{self as composite};
use crate::ui::dock::PanelId;
use crate::ui::messages::ArrowKey;
use crate::ui::window::surface_explorer::{Action, Change, SurfaceExplorerMsg};

pub const NAME: &str = "SURFACEEXPLORER";

/// The CREATECOMPOSITESURFACE EDIT line that makes `change` to its
/// composite; `None` when the composite is gone. A deleted source is left
/// out (the composite drops it at its next rebuild anyway).
pub(in crate::app) fn change_line(doc: &document::Document, change: &Change) -> Option<String> {
    let at = match change {
        Change::Switch { composite, .. } | Change::Move { composite, .. } | Change::Remove { composite, .. } | Change::Add { composite, .. } => *composite,
    };
    let c = composite::composite_of(doc, at)?;
    let mut sources: Vec<(Handle, bool)> = c.sources.iter().map(|s| (*s, c.off.contains(s))).collect();
    match change {
        Change::Switch { n, off, .. } => sources.get_mut(*n)?.1 = *off,
        Change::Move { n, up, .. } => {
            let to = if *up { n.checked_sub(1)? } else { n + 1 };
            if to >= sources.len() {
                return None;
            }
            sources.swap(*n, to);
        }
        Change::Remove { n, .. } => {
            if *n >= sources.len() {
                return None;
            }
            sources.remove(*n);
        }
        Change::Add { .. } => {}
    }
    let name_of = |h: &Handle| Some(composite::surface_name(doc, *h)).filter(|_| doc.get_entity(*h).is_some());
    let mut request = Request {
        edit: Some(composite::surface_name(doc, at)),
        method: Some(c.method.keyword().to_string()),
        ..Request::default()
    };
    for (h, off) in &sources {
        if let Some(name) = name_of(h) {
            if *off {
                request.off.push(name.clone());
            }
            request.sources.push(name);
        }
    }
    if let Change::Add { surface, .. } = change {
        request.sources.push(surface.clone());
    }
    Some(command_line(&request))
}

/// The CREATECOMPOSITESURFACE EDIT line that makes the composite `at`
/// again from its sources as they are.
fn rebuild_line(doc: &document::Document, at: Handle) -> Option<String> {
    change_line(doc, &Change::Switch { composite: at, n: usize::MAX, off: false }).or_else(|| {
        let c = composite::composite_of(doc, at)?;
        let names = |hs: &[Handle]| -> Vec<String> { hs.iter().filter(|h| doc.get_entity(**h).is_some()).map(|h| composite::surface_name(doc, *h)).collect() };
        Some(command_line(&Request {
            edit: Some(composite::surface_name(doc, at)),
            method: Some(c.method.keyword().to_string()),
            sources: names(&c.sources),
            off: names(&c.off),
            ..Request::default()
        }))
    })
}

fn start_surfaceexplorer(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.float_on_first_open(PanelId::SurfaceExplorer);
    let task = app.dock_set_open(PanelId::SurfaceExplorer, true);
    app.palettes.surface_explorer.show = true;
    app.refresh_surface_explorer();
    Some(Task::batch([task, app.finish_dispatch(command_text)]))
}

impl OpenCADStudio {
    /// Makes the pallet's list again when the tab in front or its drawing
    /// changed since it was made. Behind another pallet it waits until it
    /// is on screen.
    pub(in crate::app) fn refresh_surface_explorer(&mut self) {
        let id = PanelId::SurfaceExplorer;
        if !self.dock_panel_visible(id) || !self.dock_panel_on_screen(id) {
            return;
        }
        let Some(tab) = self.tabs.get(self.active_tab) else { return };
        let revision = tab.scene.epochs.geometry_epoch.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ tab.edit_revision;
        if self.palettes.surface_explorer.made_from == Some((tab.id, revision)) {
            return;
        }
        let cache = self.palettes.surface_facts.entry(tab.id).or_default();
        let rows = tab.scene.surface_tree(cache);
        let mut names: Vec<String> = super::surfaces::surfaces(&tab.scene.session.document).into_iter().map(|(n, _)| n).collect();
        names.sort_by_key(|n| n.to_lowercase());
        let id = tab.id;
        self.palettes.surface_facts.retain(|t, _| self.tabs.iter().any(|tab| tab.id == *t));
        self.palettes.surface_explorer.set_rows(id, revision, rows, names);
    }

    pub(in crate::app) fn on_surface_explorer(&mut self, m: SurfaceExplorerMsg) -> Task<Message> {
        let i = self.active_tab;
        if let Some(change) = self.palettes.surface_explorer.change(&m) {
            self.palettes.surface_explorer.keys_active = true;
            return match change_line(&self.tabs[i].scene.session.document, &change) {
                Some(line) => self.run_command_line(&line),
                None => Task::none(),
            };
        }
        if let SurfaceExplorerMsg::Act(k, action) = m {
            self.palettes.surface_explorer.update(m);
            let Some(h) = self.palettes.surface_explorer.rows.get(k).map(|r| r.handle) else { return Task::none() };
            if self.tabs[i].scene.session.document.get_entity(h).is_none() {
                return Task::none();
            }
            return self.surface_explorer_act(i, h, action);
        }
        if matches!(m, SurfaceExplorerMsg::Select(_) | SurfaceExplorerMsg::Menu(_)) {
            self.panel_lists_release_keys();
            self.palettes.surface_explorer.keys_active = true;
        }
        self.palettes.surface_explorer.update(m);
        Task::none()
    }

    fn surface_explorer_select(&mut self, i: usize, h: Handle) {
        self.tabs[i].scene.replace_selection_exact(&[h]);
        self.refresh_properties();
    }

    fn surface_explorer_act(&mut self, i: usize, h: Handle, action: Action) -> Task<Message> {
        match action {
            Action::ZoomTo => {
                self.tabs[i].scene.remember_current_view();
                if !self.tabs[i].scene.zoom_to_entities(&[h]) {
                    self.command_line.push_error(crate::t!("ZOOM: selected objects have no visible bounds.").as_ref());
                }
                Task::none()
            }
            Action::Select => {
                self.surface_explorer_select(i, h);
                Task::none()
            }
            Action::Properties => {
                self.surface_explorer_select(i, h);
                self.dock_set_open(PanelId::Properties, true)
            }
            Action::Rebuild => match rebuild_line(&self.tabs[i].scene.session.document, h) {
                Some(line) => self.run_command_line(&line),
                None => Task::none(),
            },
            Action::Edit => {
                self.surface_explorer_select(i, h);
                self.run_command_line("CREATECOMPOSITESURFACE")
            }
        }
    }

    /// Up and Down in the list once a row was clicked; Ctrl+Up and
    /// Ctrl+Down move the selected source in its composite.
    pub(in crate::app) fn surface_explorer_arrow(&mut self, direction: ArrowKey, ctrl: bool) -> Option<Task<Message>> {
        let p = &self.palettes.surface_explorer;
        if !p.keys_active || !p.show || !matches!(direction, ArrowKey::Up | ArrowKey::Down) || p.selected.is_none() {
            return None;
        }
        if ctrl {
            let m = if matches!(direction, ArrowKey::Up) { SurfaceExplorerMsg::Up } else { SurfaceExplorerMsg::Down };
            return Some(self.on_surface_explorer(m));
        }
        self.palettes.surface_explorer.arrow(direction);
        Some(Task::none())
    }
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&[NAME], start_surfaceexplorer));

inventory::submit!(crate::command::CommandRegistration { names: &[NAME] });
