//! The View Templates window (VIEWTEMPLATE): opens it, keeps what it shows of
//! the drawing up to date, and writes its templates to the drawing.

use document::EntityType;
use iced::Task;
use ocs_session::view_template_import::Import;
use ocs_session::view_templates::{self as templates, Outcome, ViewTemplate};
use rustc_hash::FxHashMap;
use std::sync::Arc;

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
    /// The import that the window waits for.
    pub(super) importing: Option<i64>,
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
                importing: None,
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
            Some(ViewTemplatesMsg::Import) => {
                let number = templates::new_id();
                dialog.importing = Some(number);
                return pick_import(number);
            }
            #[cfg(not(target_arch = "wasm32"))]
            Some(ViewTemplatesMsg::ImportPicked(number, path))
                if dialog.importing == Some(number) =>
            {
                let file = path.file_name().unwrap_or(path.as_os_str());
                let file = file.to_string_lossy().into_owned();
                return crate::app::update::background_task(
                    crate::t!("Import view templates"),
                    move || {
                        crate::io::load_file(&path)
                            .map(|document| Arc::new(Import::read(&document)))
                    },
                    move |read| {
                        Message::ViewTemplates(ViewTemplatesMsg::ImportRead(number, file, read))
                    },
                );
            }
            Some(ViewTemplatesMsg::ImportRead(number, file, read))
                if dialog.importing == Some(number) =>
            {
                dialog.importing = None;
                self.import_view_templates(&file, read);
            }
            _ => {}
        }
        Task::none()
    }

    /// Puts the templates of the drawing `file` in the window. The drawing
    /// itself changes at Apply.
    fn import_view_templates(&mut self, file: &str, read: Result<Arc<Import>, String>) {
        let Some(dialog) = self.dialogs.view_templates.as_mut() else {
            return;
        };
        let note = match read {
            Ok(from) if from.templates.is_empty() => {
                Err(crate::tf!("No view templates in {file}."))
            }
            Ok(from) => {
                let [added, replaced, same] = dialog.state.import(from);
                Ok(crate::tf!(
                    "{file}: {added} new, {replaced} replaced, {same} the same."
                ))
            }
            Err(why) => Err(crate::tf!("Import view templates: {why}.")),
        };
        match &note {
            Ok(done) => self.command_line.push_output(done.as_ref()),
            Err(why) => self.command_line.push_error(why.as_ref()),
        }
        let (Ok(note) | Err(note)) = note;
        dialog.state.set_note(note.into_owned());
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
        let mut all = templates::merged(stored.clone(), state.base(), &edited);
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
        if let Some(dialog) = &self.dialogs.view_templates {
            bring_imported(scene, &dialog.state, &mut all);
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

/// Makes the linetypes and scales that the imported templates among `all` name
/// and the drawing lacks, and points the rules at them.
fn bring_imported(scene: &mut crate::scene::Scene, state: &State, all: &mut [ViewTemplate]) {
    if state.imports().next().is_none() {
        return;
    }
    for template in all {
        for rule in &mut template.rules {
            let linetype = rule.settings.linetype;
            if let Some((from, name)) = linetype.and_then(|own| state.brought_linetype(own)) {
                rule.settings.linetype = from.bring_linetype(&mut scene.session.document, name);
            }
        }
        if let Some(name) = &template.scale {
            let from = state.imports().find_map(|import| import.scale(name));
            scene.bring_view_template_scale(name, from);
        }
    }
}

/// Asks for the drawing of the import `number`.
fn pick_import(number: i64) -> Task<Message> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        Task::perform(crate::io::pick_view_templates_path(), move |path| {
            path.map_or(Message::Noop, |path| {
                Message::ViewTemplates(ViewTemplatesMsg::ImportPicked(number, path))
            })
        })
    }
    #[cfg(target_arch = "wasm32")]
    {
        Task::perform(
            async {
                crate::io::pick_and_parse_web(
                    crate::t!("Import view templates").as_ref(),
                    crate::t!("Drawings and standards").as_ref(),
                    &["dwg", "dws", "dwt", "dxf", "DWG", "DWS", "DWT", "DXF"],
                )
                .await
                .map(|picked| picked.map(|(name, doc)| (name, Arc::new(Import::read(&doc)))))
            },
            move |picked| {
                let (file, read) = match picked {
                    Ok(Some((file, import))) => (file, Ok(import)),
                    Ok(None) => return Message::Noop,
                    Err(why) => (String::new(), Err(why)),
                };
                Message::ViewTemplates(ViewTemplatesMsg::ImportRead(number, file, read))
            },
        )
    }
}
