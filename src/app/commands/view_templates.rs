//! VIEWTEMPLATE: named sets of layer rules, with an optional scale, that
//! viewports follow. Alone it opens the View Templates window. With an option it
//! does one step: `LIST`, `FROMSTATE state [name]`, `SCALE name scale`,
//! `LINK name`, `UNLINK`, `UPDATE [name]`, `RESET` and `DELETE name`. A name with spaces
//! stands in quotes. LINK, UNLINK and RESET are for the active viewport, or
//! else for the selected ones.

use document::{EntityType, Handle};
use iced::Task;
use ocs_session::view_templates::{self as templates, Outcome, ViewTemplate};

use super::keynotes::first_word;
use crate::app::{Message, OpenCADStudio};

pub(super) const COMMAND: &str = "VIEWTEMPLATE";

fn start_view_templates(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    app.open_view_templates(i);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["VIEWTEMPLATE"],
    start_view_templates
));
inventory::submit!(crate::command::CommandRegistration {
    names: &["VIEWTEMPLATE"]
});

fn start_view_template_step(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let (_, line) = first_word(command_text);
    let (step, rest) = first_word(line);
    match step.to_ascii_uppercase().as_str() {
        "LIST" => app.list_view_templates(i),
        "FROMSTATE" => {
            let (state, name) = first_word(rest);
            let name = first_word(name).0;
            app.view_template_from_state(i, state, if name.is_empty() { state } else { name });
        }
        "SCALE" => {
            let (name, scale) = first_word(rest);
            app.scale_view_template(i, name, first_word(scale).0);
        }
        "LINK" => app.link_view_template(i, first_word(rest).0),
        "UNLINK" => app.unlink_view_template(i),
        "UPDATE" => app.update_view_templates(i, first_word(rest).0),
        "RESET" => app.reset_view_template(i),
        "DELETE" => app.delete_view_template(i, first_word(rest).0),
        _ => app.command_line.push_error(
            crate::t!(
                "VIEWTEMPLATE: use LIST, FROMSTATE, SCALE, LINK, UNLINK, UPDATE, RESET or DELETE."
            )
            .as_ref(),
        ),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "VIEWTEMPLATE ",
    start: start_view_template_step,
});

impl OpenCADStudio {
    fn list_view_templates(&mut self, i: usize) {
        let scene = &self.tabs[i].scene;
        let document = &scene.session.document;
        let all = templates::templates(document);
        if all.is_empty() {
            self.command_line.push_output(
                crate::t!(
                    "VIEWTEMPLATE: no view templates. FROMSTATE makes one from a layer state."
                )
                .as_ref(),
            );
            return;
        }
        let mut lines = Vec::new();
        for ViewTemplate {
            id,
            name,
            scale,
            rules,
        } in all
        {
            let linked = templates::linked_viewports(document, id);
            let exceptions: usize = linked
                .iter()
                .map(|one| scene.view_template_exceptions(*one).count())
                .sum();
            let (rules, viewports) = (rules.len(), linked.len());
            let scale = scale.unwrap_or_else(|| crate::t!("Not set").into_owned());
            lines.push(crate::tf!(
                "\"{name}\": {rules} rule(s), scale: {scale}, {viewports} viewport(s), {exceptions} exception(s)"
            ));
        }
        for line in lines {
            self.command_line.push_output(line.as_ref());
        }
    }

    /// The template `name`, or an error on the command line.
    fn named_view_template(&mut self, i: usize, name: &str) -> Option<ViewTemplate> {
        let found = templates::templates(&self.tabs[i].scene.session.document)
            .into_iter()
            .find(|template| same_name(&template.name, name));
        if found.is_none() {
            self.command_line
                .push_error(crate::tf!("VIEWTEMPLATE: no view template \"{name}\".").as_ref());
        }
        found
    }

    /// The active viewport, or else the selected ones, without the sheet's
    /// own. None is an error on the command line.
    fn view_template_viewports(&mut self, i: usize) -> Vec<Handle> {
        let scene = &self.tabs[i].scene;
        let session = &scene.session;
        let picked: Vec<Handle> = match session.active_viewport {
            _ if session.current_layout == "Model" => Vec::new(),
            Some(active) => vec![active],
            None => session.selection_set.selected.iter().copied().collect(),
        };
        let viewports: Vec<Handle> = picked
            .into_iter()
            .filter(|handle| {
                matches!(
                    session.document.get_entity(*handle),
                    Some(EntityType::Viewport(_))
                ) && !scene.is_sheet_viewport_handle(*handle)
            })
            .collect();
        if viewports.is_empty() {
            self.command_line.push_error(
                crate::t!("VIEWTEMPLATE: select one or more layout viewports first.").as_ref(),
            );
        }
        viewports
    }

    /// Refreshes the panels after a change of viewports.
    pub(super) fn view_templates_changed(&mut self, i: usize) {
        self.tabs[i].dirty = true;
        self.refresh_layer_panel();
        self.refresh_properties();
    }

    fn view_template_from_state(&mut self, i: usize, state: &str, name: &str) {
        let document = &self.tabs[i].scene.session.document;
        let Some(found) = document.layer_state(state) else {
            self.command_line
                .push_error(crate::tf!("VIEWTEMPLATE: no layer state \"{state}\".").as_ref());
            return;
        };
        let mut all = templates::templates(document);
        if all.iter().any(|template| same_name(&template.name, name)) {
            self.command_line
                .push_error(crate::tf!("VIEWTEMPLATE: \"{name}\" already exists.").as_ref());
            return;
        }
        let rules = self.tabs[i].scene.view_template_rules(&found);
        let count = rules.len();
        all.push(ViewTemplate {
            id: templates::new_id(),
            name: name.to_string(),
            scale: None,
            rules,
        });
        self.push_undo_snapshot(i, COMMAND);
        templates::store(&mut self.tabs[i].scene.session.document, &all);
        self.view_templates_changed(i);
        self.command_line.push_output(
            crate::tf!("VIEWTEMPLATE: \"{name}\" made with {count} rule(s).").as_ref(),
        );
    }

    fn scale_view_template(&mut self, i: usize, name: &str, scale: &str) {
        let Some(template) = self.named_view_template(i, name) else {
            return;
        };
        let wanted = (!scale.eq_ignore_ascii_case("NONE")).then_some(scale);
        self.push_undo_snapshot(i, COMMAND);
        let Some(outcome) = self.tabs[i]
            .scene
            .set_view_template_scale(template.id, wanted)
        else {
            self.command_line
                .push_error(crate::tf!("VIEWTEMPLATE: \"{scale}\" is not a scale.").as_ref());
            return;
        };
        self.view_templates_changed(i);
        self.report_updated(&outcome);
    }

    /// Says how many layers wait for an update: they came with the file or with
    /// an xref, which no step of the history covers. The drawing does not change.
    pub(in crate::app) fn note_waiting_layers(&mut self, i: usize) {
        let count = templates::waiting_layers(&self.tabs[i].scene.session.document);
        if count > 0 {
            self.command_line.push_info(
                crate::tf!("VIEWTEMPLATE: {count} new layer(s) match the rules of view templates. VIEWTEMPLATE UPDATE applies them.").as_ref(),
            );
        }
    }

    pub(in crate::app) fn report_updated(&mut self, outcome: &Outcome) {
        let count = outcome.changed.len();
        self.command_line
            .push_output(crate::tf!("VIEWTEMPLATE: {count} viewport(s) updated.").as_ref());
    }

    fn link_view_template(&mut self, i: usize, name: &str) {
        let Some(template) = self.named_view_template(i, name) else {
            return;
        };
        let viewports = self.view_template_viewports(i);
        if viewports.is_empty() {
            return;
        }
        self.link_viewports(i, &viewports, template);
    }

    pub(super) fn link_viewports(
        &mut self,
        i: usize,
        viewports: &[Handle],
        template: ViewTemplate,
    ) {
        self.push_undo_snapshot(i, COMMAND);
        let outcome = self.tabs[i]
            .scene
            .link_view_template(viewports, template.id);
        self.view_templates_changed(i);
        let (count, name, replaced) = (viewports.len(), template.name, outcome.replaced);
        self.command_line.push_output(
            crate::tf!("VIEWTEMPLATE: {count} viewport(s) follow \"{name}\", {replaced} setting(s) replaced.").as_ref(),
        );
    }

    fn unlink_view_template(&mut self, i: usize) {
        let viewports = self.view_template_viewports(i);
        if viewports.is_empty() {
            return;
        }
        self.unlink_viewports(i, viewports);
    }

    pub(super) fn unlink_viewports(&mut self, i: usize, viewports: Vec<Handle>) {
        self.push_undo_snapshot(i, COMMAND);
        let document = &mut self.tabs[i].scene.session.document;
        let count = viewports
            .into_iter()
            .filter(|viewport| templates::unlink(document, *viewport))
            .count();
        if count > 0 {
            self.view_templates_changed(i);
        }
        self.command_line
            .push_output(crate::tf!("VIEWTEMPLATE: {count} viewport(s) unlinked.").as_ref());
    }

    /// Brings the viewports of the template `name`, or of every template, up
    /// to date.
    fn update_view_templates(&mut self, i: usize, name: &str) {
        let ids: Vec<i64> = if name.is_empty() {
            let all = templates::templates(&self.tabs[i].scene.session.document);
            all.into_iter().map(|template| template.id).collect()
        } else {
            let Some(template) = self.named_view_template(i, name) else {
                return;
            };
            vec![template.id]
        };
        self.push_undo_snapshot(i, COMMAND);
        let mut outcome = Outcome::default();
        for id in ids {
            outcome
                .changed
                .extend(self.tabs[i].scene.update_view_template(id).changed);
        }
        if !outcome.changed.is_empty() {
            self.view_templates_changed(i);
        }
        self.report_updated(&outcome);
    }

    fn reset_view_template(&mut self, i: usize) {
        let viewports = self.view_template_viewports(i);
        if viewports.is_empty() {
            return;
        }
        self.reset_viewports(i, &viewports);
    }

    pub(super) fn reset_viewports(&mut self, i: usize, viewports: &[Handle]) {
        self.push_undo_snapshot(i, COMMAND);
        let outcome = self.tabs[i].scene.reset_view_template(viewports);
        if !outcome.changed.is_empty() {
            self.view_templates_changed(i);
        }
        self.report_updated(&outcome);
    }

    fn delete_view_template(&mut self, i: usize, name: &str) {
        let Some(template) = self.named_view_template(i, name) else {
            return;
        };
        self.push_undo_snapshot(i, COMMAND);
        let document = &mut self.tabs[i].scene.session.document;
        let count = templates::linked_viewports(document, template.id).len();
        templates::delete(document, template.id);
        self.view_templates_changed(i);
        let name = template.name;
        self.command_line.push_output(
            crate::tf!("VIEWTEMPLATE: \"{name}\" deleted, {count} viewport(s) unlinked.").as_ref(),
        );
    }
}

pub(super) fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}
