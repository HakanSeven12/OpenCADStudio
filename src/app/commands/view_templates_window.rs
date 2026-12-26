//! The View Templates window (VIEWTEMPLATE): opens it, keeps what it shows of
//! the drawing up to date, and writes its templates to the drawing.

use document::EntityType;
use iced::Task;
use ocs_session::view_templates::{self as templates, Outcome, ViewTemplate};
use rustc_hash::FxHashMap;

use super::view_templates::same_name;
use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::ui::list_keys::step;
use crate::ui::messages::ArrowKey;
use crate::ui::window::view_templates::{self as window, Drawing, Linked, State, ViewTemplatesMsg};

/// The tab, its edit count and its document epoch.
type Key = (u64, u64, u64);

pub(crate) struct ViewTemplatesDialog {
    pub(crate) state: State,
    /// What the window's view of the drawing was read from.
    key: Key,
}

impl OpenCADStudio {
    pub(super) fn open_view_templates(&mut self, i: usize) {
        self.ribbon.close_dropdown();
        // A second VIEWTEMPLATE keeps what the user has typed in the window.
        if !self.dialog_open(ModalKind::ViewTemplates) || self.dialogs.view_templates.is_none() {
            let all = templates::templates(&self.tabs[i].scene.session.document);
            self.dialogs.view_templates = Some(ViewTemplatesDialog {
                state: State::new(all, self.view_templates_drawing(i)),
                key: self.view_templates_key(i),
            });
            self.reset_modal_geometry();
        }
        self.active_modal = Some(ModalKind::ViewTemplates);
    }

    fn view_templates_key(&self, i: usize) -> Key {
        let tab = &self.tabs[i];
        (tab.id, tab.edit_revision, tab.scene.epochs.document_epoch())
    }

    fn view_templates_drawing(&self, i: usize) -> Drawing {
        let scene = &self.tabs[i].scene;
        let document = &scene.session.document;
        let mut layers: Vec<String> = document
            .layers
            .iter()
            .map(|layer| layer.name.clone())
            .collect();
        layers.sort_by_cached_key(|name| name.to_lowercase());
        let mut linetypes: Vec<_> = document
            .line_types
            .iter()
            .filter(|linetype| {
                !["ByLayer", "ByBlock"]
                    .iter()
                    .any(|own| linetype.name.eq_ignore_ascii_case(own))
            })
            .map(|linetype| (linetype.handle, linetype.name.clone()))
            .collect();
        linetypes.sort_by_cached_key(|(_, name)| name.to_lowercase());
        let mut states: Vec<String> = document
            .layer_states()
            .into_iter()
            .map(|state| state.name)
            .collect();
        states.sort_by_cached_key(|name| name.to_lowercase());
        let mut linked: FxHashMap<i64, Linked> = FxHashMap::default();
        for entity in document.entities() {
            let EntityType::Viewport(viewport) = entity else {
                continue;
            };
            let handle = viewport.common.handle;
            if let Some(link) = templates::link_of(document, handle) {
                let one = linked.entry(link.template).or_insert(Linked {
                    template: link.template,
                    ..Default::default()
                });
                one.viewports += 1;
                one.with_exceptions +=
                    usize::from(scene.view_template_exceptions(handle).count() > 0);
            }
        }
        let mut linked: Vec<Linked> = linked.into_values().collect();
        linked.sort_by_key(|one| one.template);
        Drawing {
            layers,
            linetypes,
            scales: scene
                .scale_list()
                .into_iter()
                .map(|(name, _, _)| name)
                .collect(),
            states,
            linked,
        }
    }

    /// Shows a change that something else made: another command, an undo or an
    /// xref that arrived. Templates changed in the window stay as they are
    /// there; [`Self::apply_view_templates`] puts the two together.
    pub(in crate::app) fn refresh_view_templates_window(&mut self) {
        let i = self.active_tab;
        let Some(old) = self
            .dialogs
            .view_templates
            .as_ref()
            .map(|dialog| dialog.key)
        else {
            return;
        };
        let key = self.view_templates_key(i);
        // The window closes with its drawing.
        if old == key || old.0 != key.0 {
            return;
        }
        let drawing = self.view_templates_drawing(i);
        let all = templates::templates(&self.tabs[i].scene.session.document);
        if let Some(dialog) = self.dialogs.view_templates.as_mut() {
            dialog.key = key;
            dialog.state.set_drawing(drawing);
            if !dialog.state.changed() && dialog.state.base() != all {
                dialog.state.reload(all);
            }
        }
    }

    pub(in crate::app) fn on_view_templates(&mut self, message: ViewTemplatesMsg) -> Task<Message> {
        let i = self.active_tab;
        let Some(dialog) = self.dialogs.view_templates.as_mut() else {
            return Task::none();
        };
        // The colour window can answer after another drawing came up.
        if dialog.key.0 != self.tabs[i].id {
            return Task::none();
        }
        match dialog.state.edit(message) {
            Some(ViewTemplatesMsg::FromState(name)) => {
                let scene = &self.tabs[i].scene;
                if let Some(state) = scene.session.document.layer_state(&name) {
                    dialog.state.add(ViewTemplate {
                        id: templates::new_id(),
                        name,
                        scale: None,
                        rules: scene.view_template_rules(&state),
                    });
                }
            }
            Some(ViewTemplatesMsg::Apply) => self.apply_view_templates(i),
            _ => {}
        }
        Task::none()
    }

    /// Writes the templates of the window to the drawing and brings the
    /// viewports of the changed ones up to date, in one undo step.
    fn apply_view_templates(&mut self, i: usize) {
        let Some(state) = self
            .dialogs
            .view_templates
            .as_ref()
            .map(|dialog| &dialog.state)
        else {
            return;
        };
        if !state.changed() || state.problem().is_some() {
            return;
        }
        let mut edited = state.templates().to_vec();
        for template in &mut edited {
            template.name = template.name.trim().to_string();
            for rule in &mut template.rules {
                rule.pattern = rule.pattern.trim().to_string();
            }
        }
        let stored = templates::templates(&self.tabs[i].scene.session.document);
        let all = templates::merged(stored.clone(), state.base(), &edited);
        // A command can have made a template of the same name meanwhile.
        let twice = all.iter().enumerate().find(|(index, one)| {
            all[..*index]
                .iter()
                .any(|other| same_name(&other.name, &one.name))
        });
        if let Some((_, ViewTemplate { name, .. })) = twice {
            self.command_line
                .push_error(crate::tf!("VIEWTEMPLATE: \"{name}\" already exists.").as_ref());
            return;
        }
        self.push_undo_snapshot(i, super::view_templates::COMMAND);
        let scene = &mut self.tabs[i].scene;
        for gone in &stored {
            if !all.iter().any(|template| template.id == gone.id) {
                templates::delete(&mut scene.session.document, gone.id);
            }
        }
        templates::store(&mut scene.session.document, &all);
        let mut outcome = Outcome::default();
        for template in all.iter().filter(|template| !stored.contains(template)) {
            outcome
                .changed
                .extend(scene.update_view_template(template.id).changed);
        }
        self.view_templates_changed(i);
        self.report_updated(&outcome);
        if let Some(dialog) = self.dialogs.view_templates.as_mut() {
            dialog.state.reload(all);
        }
    }

    /// Up or Down in the list of templates.
    pub(in crate::app) fn view_templates_list_step(
        &mut self,
        direction: ArrowKey,
    ) -> Option<Task<Message>> {
        let state = &mut self.dialogs.view_templates.as_mut()?.state;
        if !state.list_keys.active {
            return None;
        }
        let count = state.templates().len();
        let to = step(state.selected(), count, 1, direction)?;
        let scroll = state.list_keys.show_row(window::list_id(), to, count);
        Some(Task::batch([
            self.on_view_templates(ViewTemplatesMsg::Select(to)),
            scroll,
        ]))
    }
}
