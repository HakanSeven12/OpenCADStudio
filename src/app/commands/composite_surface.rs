//! CREATECOMPOSITESURFACE (#4772): one TIN surface made from several,
//! pasted in order (the later wins where it has triangles) or the lowest or
//! highest of them everywhere, kept live
//! (`crate::scene::composite_surface`).
//!
//! Bare, the command opens its palette; with options
//! (`crate::modules::civil::composite`) it runs as typed, for scripts. EDIT
//! makes an existing composite again from the sources and method given.
//! With one composite selected the palette opens on it; the right-click
//! menu's Edit Composite Surface is that.

use document::types::Color;
use document::Handle;
use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::composite::{parse, Request, NAME};
use crate::scene::composite_surface::{
    self as composite, Composite, CompositeProperties, Method, Standing,
};
use crate::scene::ChangeKind;
use crate::ui::messages::ArrowKey;
use crate::ui::window::composite_surface::{Existing, State};

/// The name a new composite starts with.
const NEW_NAME: &str = "New Composite Surface";

/// The name a new composite takes: "New Composite Surface", or the first
/// numbered one no surface has.
fn free_name(taken: &[String]) -> String {
    if taken.iter().any(|t| t.eq_ignore_ascii_case(NEW_NAME)) {
        super::surfaces::numbered(NEW_NAME, taken)
    } else {
        NEW_NAME.to_string()
    }
}

/// The drawing's composites as the palette lists them.
fn existing(doc: &document::Document) -> Vec<Existing> {
    let names = super::surfaces::surfaces(doc);
    let name_of = |h: Handle| {
        names
            .iter()
            .find(|(_, v)| *v == h.value())
            .map(|(n, _)| n.clone())
            .unwrap_or_else(|| format!("{:X}", h.value()))
    };
    names
        .iter()
        .filter_map(|(name, h)| {
            let h = Handle::new(*h);
            let c = composite::composite_of(doc, h)?;
            let entity = doc.get_entity(h)?;
            Some(Existing {
                name: name.clone(),
                description: description_of(doc, h),
                layer: entity.common().layer.clone(),
                color: match entity.common().color {
                    Color::Index(n) => Some(n),
                    _ => None,
                },
                method: c.method.keyword().to_string(),
                off: c.off.iter().copied().map(name_of).collect(),
                sources: c.sources.into_iter().map(name_of).collect(),
            })
        })
        .collect()
}

pub(super) fn description_of(doc: &document::Document, h: Handle) -> String {
    let Some(document::EntityType::Extended(x)) = doc.get_entity(h) else {
        return String::new();
    };
    let document::entities::ExtendedEntityData::Civil(a) = &x.data else {
        return String::new();
    };
    let strings = a.decode().strings;
    if strings.len() >= 3 {
        strings[strings.len() - 2].clone()
    } else {
        String::new()
    }
}

/// The composite surface selected, when it is the only thing selected.
pub(in crate::app) fn selected_composite(scene: &crate::scene::Scene) -> Option<Handle> {
    let selected = &scene.session.selection_set.selected;
    let handle = selected.iter().next().filter(|_| selected.len() == 1)?;
    is_composite(scene, *handle).then_some(*handle)
}

/// Whether `handle` is a composite surface.
pub(in crate::app) fn is_composite(scene: &crate::scene::Scene, handle: Handle) -> bool {
    composite::composite_of(&scene.session.document, handle).is_some()
}

/// The Properties section of the composite surface `handle`: its method,
/// its sources in order and whether it is up to date. `None` for anything
/// else.
pub(in crate::app) fn properties(
    scene: &crate::scene::Scene,
    handle: Handle,
) -> Option<crate::scene::model::object::PropSection> {
    use crate::entities::common::ro_prop;
    let doc = &scene.session.document;
    let c = composite::composite_of(doc, handle)?;
    let method = crate::ui::window::composite_surface::method_label(c.method.keyword());
    let mut props = vec![ro_prop(&crate::t!("Method"), "composite_method", method)];
    props.extend(c.sources.iter().enumerate().map(|(k, s)| {
        let name = if doc.get_entity(*s).is_none() {
            crate::t!("(deleted)").into_owned()
        } else if c.off.contains(s) {
            crate::tf!("{} (off)", composite::surface_name(doc, *s)).into_owned()
        } else {
            composite::surface_name(doc, *s)
        };
        ro_prop(&crate::tf!("Source {}", k + 1), "composite_source", name)
    }));
    let standing = match scene.composite_standing(handle)? {
        Standing::UpToDate => crate::t!("Up to date").into_owned(),
        Standing::NotChecked => crate::t!("Not checked in this session").into_owned(),
        Standing::SourceDeleted => {
            crate::t!("Out of date: a source surface was deleted").into_owned()
        }
        Standing::SourceOutOfDate(name) => {
            crate::tf!("Out of date: its source \"{}\" is out of date", name).into_owned()
        }
        Standing::Failed(reason) => {
            crate::tf!("Out of date, the last update failed: {}", reason).into_owned()
        }
    };
    props.push(ro_prop(&crate::t!("Status"), "composite_status", standing));
    Some(crate::scene::model::object::PropSection {
        title: crate::t!("Composite Surface").into_owned(),
        props,
    })
}

fn layers(doc: &document::Document) -> Vec<String> {
    let mut names: Vec<String> = doc.layers.iter().map(|l| l.name.clone()).collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

fn start_createcompositesurface(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let request = match parse(command_text) {
        Ok(r) => r,
        Err(e) => {
            app.command_line.push_error(&format!("{NAME}: {e}"));
            return Some(Task::none());
        }
    };
    if request != Request::default() {
        app.composite_surface(i, &request);
        return Some(Task::none());
    }
    let doc = &app.tabs[i].scene.session.document;
    let surfaces: Vec<String> = super::surfaces::surfaces(doc)
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    if surfaces.is_empty() {
        app.command_line.push_error(&crate::tf!(
            "{}: the drawing has no surface to make a composite of.",
            NAME
        ));
        return Some(Task::none());
    }
    let name = free_name(&surfaces);
    let layer = app.tabs[i].active_layer.clone();
    let mut state = State::new(surfaces, layers(doc), existing(doc), name, layer);
    if let Some(selected) = selected_composite(&app.tabs[i].scene) {
        let name = composite::surface_name(doc, selected);
        if let Some(c) = state.composites.iter().find(|c| c.name == name).cloned() {
            state.edit(&c);
        }
    }
    app.dialogs.composite_surface_dialog = Some(state);
    app.active_modal = Some(crate::app::ModalKind::CompositeSurface);
    Some(Task::none())
}

impl OpenCADStudio {
    /// Makes (or makes again) the composite surface `request` asks for, as
    /// one undo step, and reports it. The palette, when open, then shows it.
    fn composite_surface(&mut self, i: usize, request: &Request) {
        match self.run_composite_surface(i, request) {
            Ok((message, name)) => {
                self.command_line.push_info(&message);
                let doc = &self.tabs[i].scene.session.document;
                let composites = existing(doc);
                let surfaces: Vec<String> = super::surfaces::surfaces(doc)
                    .into_iter()
                    .map(|(n, _)| n)
                    .collect();
                let new_name = free_name(&surfaces);
                if let Some(state) = &mut self.dialogs.composite_surface_dialog {
                    state.surfaces = surfaces;
                    state.composites = composites;
                    state.new_name = new_name;
                    if let Some(made) = state.composites.iter().find(|c| c.name == name).cloned() {
                        state.edit(&made);
                    }
                }
            }
            Err(e) => self.command_line.push_error(&format!("{NAME}: {e}")),
        }
    }

    fn run_composite_surface(
        &mut self,
        i: usize,
        request: &Request,
    ) -> Result<(String, String), String> {
        let doc = &self.tabs[i].scene.session.document;
        let surfaces = super::surfaces::surfaces(doc);
        let handle_of = |name: &str| {
            surfaces
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(_, h)| Handle::new(*h))
        };
        let sources = request
            .sources
            .iter()
            .map(|s| {
                handle_of(s).ok_or_else(|| crate::tf!("no surface named \"{}\".", s).into_owned())
            })
            .collect::<Result<Vec<_>, _>>()?;
        let off: Vec<Handle> = request
            .off
            .iter()
            .filter_map(|s| handle_of(s))
            .collect();
        let on = sources.len() - off.len();
        let method = Method::from_keyword(request.method.as_deref().unwrap_or("PASTE"))
            .unwrap_or(Method::PasteInOrder);
        let color = request.color.map(Color::Index);
        let layer = request
            .layer
            .clone()
            .unwrap_or_else(|| self.tabs[i].active_layer.clone());
        if doc.layers.get(&layer).is_none() {
            return Err(crate::tf!("no layer named \"{}\".", layer).into_owned());
        }
        let method_name = match method {
            Method::PasteInOrder => crate::t!("pasted in order"),
            Method::Lowest => crate::t!("the lowest"),
            Method::Highest => crate::t!("the highest"),
        };
        match &request.edit {
            Some(name) => {
                let handle = handle_of(name)
                    .ok_or_else(|| crate::tf!("no surface named \"{}\".", name).into_owned())?;
                let old = composite::composite_of(doc, handle).ok_or_else(|| {
                    crate::tf!("\"{}\" is not a composite surface.", name).into_owned()
                })?;
                // Worked out before the undo snapshot, so a refusal leaves no empty undo step.
                let prepared =
                    composite::prepare_switched(doc, Some(handle), method, &sources, &off)?;
                self.push_undo_snapshot(i, NAME);
                let doc = &mut self.tabs[i].scene.session.document;
                composite::apply_update(doc, handle, &prepared)?;
                // Without LAYER (the Surface Explorer's lines) the layer and
                // colour stay.
                if request.layer.is_some() {
                    composite::set_layer_and_color(doc, handle, &layer, color)?;
                }
                self.finish_composite(i, &[(handle, ChangeKind::Modified)]);
                let unchanged = old
                    == Composite {
                        method,
                        sources: sources.clone(),
                        off: off.clone(),
                    };
                let message = if unchanged {
                    crate::tf!(
                        "Composite surface \"{}\" made again: {} source(s), {}.",
                        name,
                        on,
                        method_name
                    )
                } else {
                    crate::tf!(
                        "Composite surface \"{}\" changed: {} source(s), {}.",
                        name,
                        on,
                        method_name
                    )
                };
                Ok((message.into_owned(), name.clone()))
            }
            None => {
                let name = request
                    .name
                    .clone()
                    .map(|n| n.trim().to_string())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| {
                        free_name(&surfaces.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>())
                    });
                if handle_of(&name).is_some() {
                    return Err(
                        crate::tf!("a surface named \"{}\" already exists.", name).into_owned()
                    );
                }
                let prepared = composite::prepare_switched(doc, None, method, &sources, &off)?;
                let props = CompositeProperties {
                    name: name.clone(),
                    description: request.description.clone().unwrap_or_default(),
                    layer,
                    color,
                };
                self.push_undo_snapshot(i, NAME);
                let doc = &mut self.tabs[i].scene.session.document;
                let handle = composite::apply_create(doc, &props, &prepared)?;
                self.finish_composite(i, &[(handle, ChangeKind::Added)]);
                Ok((
                    crate::tf!(
                        "Composite surface \"{}\" created: {} source(s), {}.",
                        name,
                        on,
                        method_name
                    )
                    .into_owned(),
                    name,
                ))
            }
        }
    }

    fn finish_composite(&mut self, i: usize, changes: &[(Handle, ChangeKind)]) {
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_entities(changes);
        for (handle, _) in changes {
            self.tabs[i].scene.note_composite_made(*handle);
        }
        self.refresh_properties();
    }

    /// Up and Down in the palette's source list, once a source is picked;
    /// Ctrl+Up and Ctrl+Down move the picked source.
    pub(in crate::app) fn composite_surface_arrow(
        &mut self,
        msg: &Message,
    ) -> Option<Task<Message>> {
        let (direction, ctrl) = match msg {
            Message::ArrowKeyPressed {
                direction,
                shortcut,
                ..
            } => (*direction, shortcut.to_ascii_uppercase().contains("CTRL+")),
            Message::Shortcut(crate::ui::window::shortcuts::ShortcutMsg::Pressed(key)) => {
                let ctrl = key.starts_with("CTRL+");
                match key.trim_start_matches("CTRL+") {
                    "ARROWUP" => (ArrowKey::Up, ctrl),
                    "ARROWDOWN" => (ArrowKey::Down, ctrl),
                    _ => return None,
                }
            }
            _ => return None,
        };
        if !matches!(direction, ArrowKey::Up | ArrowKey::Down) {
            return None;
        }
        let state = self.dialogs.composite_surface_dialog.as_mut()?;
        state.selected?;
        state.arrow(direction, ctrl);
        Some(Task::none())
    }
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd
        .split_whitespace()
        .next()
        .is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_createcompositesurface,
});

inventory::submit!(crate::command::CommandRegistration {
    names: &["CREATECOMPOSITESURFACE"]
});

#[cfg(test)]
#[path = "composite_surface_tests.rs"]
mod tests;
