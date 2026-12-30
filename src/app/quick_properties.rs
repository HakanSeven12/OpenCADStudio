//! What Quick Properties and the tooltip show of a panel, and when Quick
//! Properties is there.

use super::OpenCADStudio;
use crate::entities::property_catalog;
use crate::ui::cui::object_props::Which;
use crate::ui::properties::{PropBox, PropertiesPanel};

/// Of a larger selection the kinds are not told apart further than the
/// object alone says.
const TOLD_APART: usize = 2_000;

impl OpenCADStudio {
    /// Whether Quick Properties is on for drawing `i`: always when it is
    /// switched on, else while the object a double-click opened it for is
    /// selected. Not after its ✕, until the selection changes.
    pub(in crate::app) fn quick_properties_shown(&self, i: usize) -> bool {
        let tab_now = &self.tabs[i];
        if tab_now.properties.quick.closed {
            return false;
        }
        self.prefs.quick_properties
            || self.quick_properties_for.is_some_and(|(tab, handle)| {
                let selected = &tab_now.scene.session.selection_set.selected;
                tab_now.id == tab && selected.contains(&handle)
            })
    }

    /// The kinds of object `panel` is of, each with whether the object is
    /// closed.
    fn box_kinds<'p>(&self, i: usize, panel: &'p PropertiesPanel) -> &'p [(String, bool)] {
        panel.quick.kinds.get_or_init(|| {
            let mut handles = panel.selected_handles();
            if handles.is_empty() {
                handles.clone_from(&panel.source_handles);
            }
            let doc = &self.tabs[i].scene.session.document;
            let mut out: Vec<(String, bool)> = Vec::new();
            for &handle in &handles {
                let Some(entity) = doc.get_entity(handle) else {
                    continue;
                };
                let kind = if handles.len() > TOLD_APART {
                    Some(super::update::context_menu::object_kind(doc, entity))
                } else {
                    self.double_click_kind(i, handle)
                };
                let kind = property_catalog::dimension_kind(entity).or(kind);
                let closed = property_catalog::is_closed(entity);
                let kind = kind.unwrap_or_default();
                if !out.iter().any(|(k, c)| k == kind && *c == closed) {
                    out.push((kind.to_string(), closed));
                }
            }
            out
        })
    }

    /// The box of `panel`, by the lists of the customization file.
    pub(in crate::app) fn property_box(
        &self,
        i: usize,
        panel: &PropertiesPanel,
        which: Which,
    ) -> PropBox<'_> {
        PropBox::of(which, self.cui.resolved(), self.box_kinds(i, panel))
    }

    /// What Quick Properties shows in drawing `i`; `None` when it is not
    /// there.
    pub(in crate::app) fn quick_box(&self, i: usize) -> Option<PropBox<'_>> {
        if !self.quick_properties_shown(i) {
            return None;
        }
        let panel = &self.tabs[i].properties;
        if panel.source_handles.is_empty() {
            return None;
        }
        // For the kinds in the list only (QPMODE 2); one a double-click
        // asked for shows whatever the kind.
        if self.prefs.quick_properties
            && self.prefs.quick_properties_listed
            && self.quick_properties_for.is_none()
        {
            let cui = self.cui.resolved();
            let listed = |kind: &str| {
                cui.object_props_for(kind)
                    .is_some_and(|props| props.quick.is_some())
            };
            if !self
                .box_kinds(i, panel)
                .iter()
                .all(|(kind, _)| listed(kind))
            {
                return None;
            }
        }
        let fold = self.prefs.quick_properties_collapse && !panel.quick.unfolded;
        let shown = PropBox {
            fold: fold.then(|| usize::from(self.prefs.quick_properties_rows.max(1))),
            ..self.property_box(i, panel, Which::Quick)
        };
        shown.has_rows(panel).then_some(shown)
    }
}
