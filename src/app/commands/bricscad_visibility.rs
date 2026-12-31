//! VISIBILITYSTATES and its palette (VISIBILITYSTATESPANELOPEN): the
//! visibility states of a BricsCAD parametric block, in model space of the
//! block's own drawing (see `scene::bricscad_parameters::author`).

use crate::app::{Message, OpenCADStudio};
use crate::command::CadCommand;
use crate::modules::draw::modify::visibilitystates::{VisibilityStatesCommand, SEP};
use crate::scene::bricscad_parameters::{self as bricscad, Action, Manage};
use crate::ui::window::bricscad_visibility::{Model, Naming, VisMsg};
use document::Handle;
use iced::Task;
use std::rc::Rc;

/// Marks the step that runs after the objects are picked.
const PICKED: &str = "PICKED";

impl OpenCADStudio {
    /// Model space, the block of a BricsCAD block drawing. A block definition
    /// is left alone: the anonymous copies its references show would keep the
    /// states it had.
    fn visibility_states_owner(&mut self, i: usize) -> Option<Handle> {
        if let Some(owner) = Self::model_space_owner(&self.tabs[i]) {
            return Some(owner);
        }
        self.command_line.push_error(
            crate::t!(
                "VISIBILITYSTATES works in model space: open the drawing of the BricsCAD block."
            )
            .as_ref(),
        );
        None
    }

    fn model_space_owner(tab: &crate::app::DocumentTab) -> Option<Handle> {
        (tab.active_block_edit_session().is_none() && tab.scene.session.current_layout == "Model")
            .then_some(tab.scene.session.document.header.model_space_block_handle)
    }


    /// Ask for the objects of `cmd` (`_VISIBILITYSTATES` with its fields).
    fn pick_for_bricscad_visibility(&mut self, i: usize, cmd: &str) {
        use crate::modules::draw::select::SelectObjectsCommand;
        self.tabs[i].scene.session.deselect_all();
        let pending = format!("{cmd}{SEP}{PICKED}");
        let command =
            SelectObjectsCommand::with_prompt("VISIBILITYSTATES", &pending, "Select objects:");
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
    }

    /// One VISIBILITYSTATES step on model space of tab `i`, one undo step;
    /// whether it was done.
    fn apply_bricscad_visibility(
        &mut self,
        i: usize,
        parameter: &str,
        state: &str,
        action: Action,
        objects: &[Handle],
    ) -> bool {
        let done = self.edit_visibility_states(i, |scene, owner| {
            scene.edit_bricscad_visibility(owner, parameter, state, action, objects)
        });
        if !done {
            return false;
        }
        if action != Action::Select {
            self.tabs[i].scene.session.deselect_all();
        }
        let document = &self.tabs[i].scene.session.document;
        let owner = document.header.model_space_block_handle;
        if let Some(shown) = bricscad::parameter_states(document, owner)
            .into_iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(parameter))
            .and_then(|_| bricscad::current_state(document, owner, parameter))
        {
            self.command_line
                .push_output(crate::tf!("Current visibility state: {}", shown).as_ref());
        }
        self.refresh_properties();
        true
    }

    /// One change of the visibility setup of model space of tab `i`, one undo
    /// step; whether it was done.
    fn edit_visibility_states(
        &mut self,
        i: usize,
        edit: impl FnOnce(&mut crate::scene::Scene, Handle) -> Result<(), &'static str>,
    ) -> bool {
        let Some(owner) = self.visibility_states_owner(i) else {
            return false;
        };
        // The edit runs on a copy, so a refusal leaves the drawing as it was;
        // what the editor holds goes into the drawing first.
        self.tabs[i].scene.sync_native_parametric_graph();
        let mut scene = crate::scene::Scene::new();
        scene.session.document = self.tabs[i].scene.session.document.clone();
        scene.load_named_parameters_from_document();
        scene.load_parametric_constraints_from_document();
        match edit(&mut scene, owner) {
            Ok(()) => {
                self.push_undo_snapshot(i, "VISIBILITYSTATES");
                self.apply_action_document_and_bump(i, scene.session.document);
                self.tabs[i].scene.load_named_parameters_from_document();
                self.tabs[i]
                    .scene
                    .load_parametric_constraints_from_document();
                self.tabs[i].dirty = true;
                self.finish_pending_history(i);
                self.refresh_properties();
                true
            }
            Err(error) => {
                self.command_line.push_error(crate::t!(error).as_ref());
                false
            }
        }
    }

    pub(in crate::app) fn set_bricscad_visibility_panel(&mut self, open: bool) {
        let id = crate::ui::dock::PanelId::BricscadVisibility;
        self.palettes.bricscad_visibility.show = open;
        if open {
            self.dock_open_at_default(id);
        } else {
            self.dock_unpeek(id);
        }
        self.apply_named_selection_reveal();
    }

    /// The objects the Visibility States palette draws faded in the active tab.
    pub(in crate::app) fn faded_visibility_members(&self) -> Vec<Handle> {
        let panel = &self.palettes.bricscad_visibility;
        let tab = &self.tabs[self.active_tab];
        if !(panel.show && panel.show_hidden) || tab.is_start {
            return Vec::new();
        }
        self.bricscad_visibility_model(tab)
            .map(|model| model.hidden.clone())
            .unwrap_or_default()
    }

    /// What the palette shows of `tab`: model space's parameters, read once
    /// per change of the drawing; `None` outside model space.
    pub(in crate::app) fn bricscad_visibility_model(
        &self,
        tab: &crate::app::DocumentTab,
    ) -> Option<Rc<Model>> {
        Self::model_space_owner(tab)?;
        let key = (
            tab.id,
            tab.edit_revision,
            crate::i18n::language_generation(),
        );
        let mut cache = self.palettes.bricscad_visibility.cache.borrow_mut();
        match cache.as_ref() {
            Some((at, model)) if *at == key => Some(model.clone()),
            _ => {
                let model = Rc::new(crate::ui::window::bricscad_visibility::read(
                    &tab.scene.session.document,
                ));
                *cache = Some((key, model.clone()));
                Some(model)
            }
        }
    }

    pub(in crate::app) fn on_bricscad_visibility(&mut self, message: VisMsg) -> Task<Message> {
        let i = self.active_tab;
        let panel = &mut self.palettes.bricscad_visibility;
        match message {
            VisMsg::Select(parameter, state) => {
                self.apply_bricscad_visibility(i, &parameter, &state, Action::Select, &[]);
            }
            VisMsg::Open(parameter, state) => {
                panel.page = Some((parameter, state));
                panel.naming = None;
                panel.new_state = None;
                panel.new_parameter = None;
            }
            VisMsg::Move(parameter, state, up) => {
                let action = if up { Action::MoveUp } else { Action::MoveDown };
                self.apply_bricscad_visibility(i, &parameter, &state, action, &[]);
            }
            VisMsg::Back => panel.page = None,
            VisMsg::Fold(parameter) => {
                let key = parameter.to_uppercase();
                if let Some(k) = panel.folded.iter().position(|p| *p == key) {
                    panel.folded.remove(k);
                } else {
                    panel.folded.push(key);
                }
            }
            VisMsg::NewParameter => {
                panel.new_parameter = Some(Default::default());
                panel.new_state = None;
            }
            VisMsg::NewParameterName(name) => {
                if let Some((n, _)) = panel.new_parameter.as_mut() {
                    *n = name;
                }
            }
            VisMsg::NewParameterState(state) => {
                if let Some((_, s)) = panel.new_parameter.as_mut() {
                    *s = state;
                }
            }
            VisMsg::NewParameterPick => {
                self.pick_for_new_visibility_parameter(i);
            }
            VisMsg::NewState(parameter) => {
                panel.new_state = Some((parameter, String::new()));
                panel.new_parameter = None;
            }
            VisMsg::NewStateName(name) => {
                if let Some((_, n)) = panel.new_state.as_mut() {
                    *n = name;
                }
            }
            VisMsg::NewStateCommit => {
                self.commit_new_visibility_state(i);
            }
            VisMsg::Name(parameter, state, clone) => {
                let name = state.clone().unwrap_or_else(|| parameter.clone());
                let name = if clone { format!("{name}_2") } else { name };
                panel.naming = Some(Naming {
                    parameter,
                    state,
                    clone,
                    name,
                });
                panel.new_parameter = None;
                panel.new_state = None;
            }
            VisMsg::NameTyped(name) => {
                if let Some(naming) = panel.naming.as_mut() {
                    naming.name = name;
                }
            }
            VisMsg::NameCommit => {
                self.commit_visibility_name(i);
            }
            VisMsg::Delete(parameter, state) => {
                panel.naming = None;
                let done = self.edit_visibility_states(i, |scene, owner| {
                    scene.manage_bricscad_visibility(
                        owner,
                        &parameter,
                        state.as_deref(),
                        Manage::Delete,
                    )
                });
                if done {
                    self.palettes.bricscad_visibility.page = None;
                }
            }
            VisMsg::ShowHidden(on) => {
                panel.show_hidden = on;
                self.apply_named_selection_reveal();
            }
            VisMsg::Cancel => {
                panel.naming = None;
                panel.new_parameter = None;
                panel.new_state = None;
            }
            VisMsg::Show(entity, shown) => {
                if let Some((parameter, state)) = panel.page.clone() {
                    let action = if shown {
                        Action::Visible
                    } else {
                        Action::Invisible
                    };
                    self.apply_bricscad_visibility(i, &parameter, &state, action, &[entity]);
                }
            }
            VisMsg::Remove(entity) => {
                if let Some((parameter, state)) = panel.page.clone() {
                    self.apply_bricscad_visibility(
                        i,
                        &parameter,
                        &state,
                        Action::Remove,
                        &[entity],
                    );
                }
            }
            VisMsg::AddObjects => {
                if let Some((parameter, state)) = panel.page.clone() {
                    if self.visibility_states_owner(i).is_some() {
                        self.pick_for_bricscad_visibility(
                            i,
                            &format!("_VISIBILITYSTATES{SEP}{parameter}{SEP}{state}{SEP}ADD"),
                        );
                    }
                }
            }
            VisMsg::Highlight(entity) => {
                if self.tabs[i].scene.session.document.get_entity(entity).is_some() {
                    self.tabs[i].scene.session.deselect_all();
                    self.tabs[i].scene.select_entity(entity, true);
                    self.refresh_properties();
                }
            }
        }
        Task::none()
    }

    /// Gives the parameter or state the name typed, or makes a copy of it so named.
    fn commit_visibility_name(&mut self, i: usize) {
        let panel = &mut self.palettes.bricscad_visibility;
        let Some(naming) = panel.naming.clone() else {
            return;
        };
        let name = naming.name.trim();
        let manage = if naming.clone {
            Manage::Clone(name)
        } else {
            Manage::Rename(name)
        };
        let done = self.edit_visibility_states(i, |scene, owner| {
            let state = naming.state.as_deref();
            scene.manage_bricscad_visibility(owner, &naming.parameter, state, manage)
        });
        // A refused name stays to be corrected.
        if done {
            let panel = &mut self.palettes.bricscad_visibility;
            panel.naming = None;
            if naming.state.is_some() {
                panel.page = Some((naming.parameter.clone(), name.to_string()));
            }
        }
    }

    /// Adds the state just named; a refused name stays to be corrected.
    fn commit_new_visibility_state(&mut self, i: usize) {
        let panel = &mut self.palettes.bricscad_visibility;
        let Some((parameter, name)) = panel.new_state.take() else {
            return;
        };
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        if self.apply_bricscad_visibility(i, &parameter, &name, Action::NewState, &[]) {
            self.palettes.bricscad_visibility.page = Some((parameter, name));
        } else {
            self.palettes.bricscad_visibility.new_state = Some((parameter, name));
        }
    }

    /// Asks for the objects the new parameter's first state starts with.
    fn pick_for_new_visibility_parameter(&mut self, i: usize) {
        let panel = &mut self.palettes.bricscad_visibility;
        let Some((name, state)) = panel.new_parameter.take() else {
            return;
        };
        let (name, state) = (name.trim().to_string(), state.trim().to_string());
        if name.is_empty() || state.is_empty() {
            panel.new_parameter = Some((name, state));
            return;
        }
        panel.page = Some((name.clone(), state.clone()));
        if self.visibility_states_owner(i).is_some() {
            self.pick_for_bricscad_visibility(
                i,
                &format!("_VISIBILITYSTATES{SEP}{name}{SEP}{state}{SEP}ADD"),
            );
        }
    }
}

fn start_visibility_states_panel_open(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.set_bricscad_visibility_panel(true);
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VISIBILITYSTATESPANELOPEN"],
    start_visibility_states_panel_open
));

fn start_visibility_states_panel_close(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.set_bricscad_visibility_panel(false);
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VISIBILITYSTATESPANELCLOSE"],
    start_visibility_states_panel_close
));

/// VISIBILITYSTATES: the states of the visibility parameters of the block
/// the selection or the Block Editor names.
fn start_visibility_states(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    let Some(owner) = app.visibility_states_owner(i) else {
        return Some(Task::none());
    };
    let parameters = bricscad::parameter_states(&app.tabs[i].scene.session.document, owner);
    let command = VisibilityStatesCommand::new(parameters);
    app.command_line.push_info(&command.prompt());
    app.command_line.set_step_options(command.options());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VISIBILITYSTATES"],
    start_visibility_states
));

/// `_VISIBILITYSTATES<SEP>parameter<SEP>state<SEP>action[<SEP>PICKED]`: the
/// states panel's actions; anything else is not this command's.
fn start_visibility_states_action(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let fields = cmd.strip_prefix("_VISIBILITYSTATES")?;
    let fields: Vec<&str> = fields.strip_prefix(SEP)?.split(SEP).collect();
    let (parameter, state, action, picked) = match fields.as_slice() {
        [parameter, state, action] => (*parameter, *state, *action, false),
        [parameter, state, action, PICKED] => (*parameter, *state, *action, true),
        _ => return Some(Task::none()),
    };
    let action = match action {
        "ADD" => Action::Add,
        "REMOVE" => Action::Remove,
        "VISIBLE" => Action::Visible,
        "INVISIBLE" => Action::Invisible,
        "SELECT" => Action::Select,
        _ => return Some(Task::none()),
    };
    if action != Action::Select && !picked && app.tabs[i].scene.session.selection_set.selected.is_empty() {
        app.pick_for_bricscad_visibility(i, cmd);
        return Some(Task::none());
    }
    app.tabs[i].active_cmd = None;
    let objects = if action == Action::Select {
        Vec::new()
    } else {
        app.tabs[i].scene.selected_handles_in_order()
    };
    app.apply_bricscad_visibility(i, parameter, state, action, &objects);
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_VISIBILITYSTATES",
    start: start_visibility_states_action,
});
