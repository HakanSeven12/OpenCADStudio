//! The view template of the selected viewports in the Properties palette: the
//! template, how many settings differ from it, and the way back.

use document::{EntityType, Handle};
use ocs_session::view_templates::{self as templates, ViewTemplate};

use crate::app::{OpenCADStudio, VARIES_LABEL};
use crate::scene::model::object::{PropSection, PropValue, Property};
use crate::ui::properties::VIEW_TEMPLATE_EXCEPTIONS;

/// The row with the template of the viewports.
pub(in crate::app) const VIEW_TEMPLATE_FIELD: &str = "vp_view_template";

impl OpenCADStudio {
    /// Adds the rows for `viewports` below their layer overrides. A drawing
    /// without templates has nothing to pick, and a sheet's own viewport
    /// follows none.
    pub(in crate::app) fn add_view_template_rows(
        &self,
        i: usize,
        viewports: &[Handle],
        sections: &mut [PropSection],
    ) {
        let scene = &self.tabs[i].scene;
        let document = &scene.session.document;
        let all = templates::templates(document);
        if all.is_empty()
            || viewports
                .iter()
                .any(|one| scene.is_sheet_viewport_handle(*one))
        {
            return;
        }
        let Some((props, at)) = sections.iter_mut().find_map(|section| {
            let at = section
                .props
                .iter()
                .position(|row| row.field == "vp_layer_overrides")?;
            Some((&mut section.props, at + 1))
        }) else {
            return;
        };
        let followed: Vec<Option<&ViewTemplate>> = viewports
            .iter()
            .map(|viewport| {
                let link = templates::link_of(document, *viewport)?;
                all.iter().find(|template| template.id == link.template)
            })
            .collect();
        let none = crate::t!("None").into_owned();
        let name = |template: Option<&ViewTemplate>| {
            template.map_or_else(|| none.clone(), |template| template.name.clone())
        };
        let same = followed.iter().all(|one| *one == followed[0]);
        let selected = if same {
            name(followed[0])
        } else {
            VARIES_LABEL.to_string()
        };
        let options = std::iter::once(none.clone())
            .chain(all.iter().map(|template| template.name.clone()))
            .collect();
        let mut rows = vec![Property {
            label: crate::t!("View template").into_owned(),
            field: VIEW_TEMPLATE_FIELD,
            value: PropValue::Choice { selected, options },
        }];
        if followed.iter().any(Option::is_some) {
            let count: usize = viewports
                .iter()
                .map(|viewport| scene.view_template_exceptions(*viewport).count())
                .sum();
            rows.push(Property {
                label: crate::t!("Template exceptions").into_owned(),
                field: VIEW_TEMPLATE_EXCEPTIONS,
                value: PropValue::ReadOnly(count.to_string()),
            });
        }
        props.splice(at..at, rows);
    }

    /// Makes `handles` follow the template picked in the row, or none.
    pub(in crate::app) fn pick_view_template(
        &mut self,
        i: usize,
        handles: &[Handle],
        picked: &str,
    ) {
        let scene = &self.tabs[i].scene;
        let document = &scene.session.document;
        // The list starts with None, so that is what the word means there.
        let template = if picked == crate::t!("None").as_ref() {
            None
        } else {
            let all = templates::templates(document);
            let Some(found) = all.into_iter().find(|template| template.name == picked) else {
                return;
            };
            Some(found)
        };
        // A viewport that follows the template already stays as it is, with no
        // undo step.
        let wanted = template.as_ref().map(|template| template.id);
        let viewports: Vec<Handle> = scene
            .without_sheet_viewports(handles)
            .into_iter()
            .filter(|handle| matches!(document.get_entity(*handle), Some(EntityType::Viewport(_))))
            .filter(|handle| {
                templates::link_of(document, *handle).map(|link| link.template) != wanted
            })
            .collect();
        if viewports.is_empty() {
            return;
        }
        match template {
            Some(template) => self.link_viewports(i, &viewports, template),
            None => self.unlink_viewports(i, viewports),
        }
    }

    /// Takes the viewports of the palette back to their templates.
    pub(in crate::app) fn back_to_view_template(&mut self, i: usize) {
        let handles = self.property_target_handles(i);
        let scene = &self.tabs[i].scene;
        let viewports: Vec<Handle> = handles
            .into_iter()
            .filter(|viewport| scene.view_template_exceptions(*viewport).count() > 0)
            .collect();
        if !viewports.is_empty() {
            self.reset_viewports(i, &viewports);
        }
    }

    /// Counts the exceptions again after a change of layers in a viewport,
    /// when the palette shows them.
    pub(in crate::app) fn refresh_view_template_rows(&mut self) {
        let sections = &self.tabs[self.active_tab].properties.sections;
        let mut rows = sections.iter().flat_map(|section| &section.props);
        if rows.any(|row| row.field == VIEW_TEMPLATE_EXCEPTIONS) {
            self.refresh_properties();
        }
    }
}
