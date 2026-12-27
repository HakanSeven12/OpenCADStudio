//! View templates in the scene: the scale of the viewports, which needs the
//! scale list, the redraw after a change, and the rules a layer state gives.

use super::Scene;
use document::layer_state::{LayerState, LayerStateMask as Mask};
use document::Handle;
use ocs_session::view_template_import::ImportedScale;
use ocs_session::view_templates::{self as templates, Outcome, Property, Rule, Settings};
use rustc_hash::FxHashSet;

/// Where a viewport differs from its template.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Exceptions {
    pub layers: Vec<(Handle, Property)>,
    pub scale: bool,
}

impl Exceptions {
    pub fn count(&self) -> usize {
        self.layers.len() + usize::from(self.scale)
    }
}

fn same_scale(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1.0e-6 * a.abs().max(b.abs())
}

impl Scene {
    /// Makes `viewports` follow the template `id`, and applies it. A sheet's
    /// own viewport shows the paper and is left out.
    pub fn link_view_template(&mut self, viewports: &[Handle], id: i64) -> Outcome {
        let mut outcome = Outcome::default();
        let mut linked = Vec::new();
        for &viewport in viewports {
            if self.is_sheet_viewport_handle(viewport) {
                continue;
            }
            let document = &mut self.session.document;
            if let Some(one) = templates::link(document, viewport, id) {
                linked.push(viewport);
                outcome.changed.extend(one.changed);
                outcome.replaced += one.replaced;
                outcome.restyled.extend(one.restyled);
            }
        }
        self.finish_view_template(id, &linked, outcome)
    }

    /// Applies the template `id` to every viewport that follows it.
    pub fn update_view_template(&mut self, id: i64) -> Outcome {
        let outcome = templates::update(&mut self.session.document, id);
        let linked = templates::linked_viewports(&self.session.document, id);
        self.finish_view_template(id, &linked, outcome)
    }

    /// Applies the templates to `layers`, which a command added or renamed.
    pub fn follow_view_templates(&mut self, layers: &FxHashSet<Handle>) -> Outcome {
        let outcome = templates::follow_layers(&mut self.session.document, layers);
        self.redraw_view_template(&outcome);
        outcome
    }

    /// The scale of the template, after its layers, and the redraw.
    fn finish_view_template(
        &mut self,
        id: i64,
        linked: &[Handle],
        mut outcome: Outcome,
    ) -> Outcome {
        let template = templates::templates(&self.session.document)
            .into_iter()
            .find(|template| template.id == id);
        // A scale that is not in the list and does not read as one leaves the
        // viewports as they are.
        let scale = template.and_then(|template| template.scale);
        let wanted = scale
            .as_ref()
            .and_then(|name| self.view_template_scale(name));
        if scale.is_none() || wanted.is_some() {
            for &viewport in linked {
                if self.follow_scale(viewport, wanted, &mut outcome) {
                    outcome.changed.push(viewport);
                }
            }
        }
        outcome.changed.sort_unstable();
        outcome.changed.dedup();
        self.redraw_view_template(&outcome);
        outcome
    }

    /// Gives `viewport` the scale `wanted`, unless it has one of its own.
    /// Returns whether anything changed.
    fn follow_scale(
        &mut self,
        viewport: Handle,
        wanted: Option<(Handle, f64)>,
        outcome: &mut Outcome,
    ) -> bool {
        let Some(link) = templates::link_of(&self.session.document, viewport) else {
            return false;
        };
        let mut changed = false;
        if let (Some((handle, factor)), Some(now)) =
            (wanted, self.viewport_effective_scale(viewport))
        {
            let (follows, new) = match link.scale {
                Some(last) => (same_scale(now, last), !same_scale(factor, last)),
                None => (true, true),
            };
            if follows && new {
                let differs = !same_scale(now, factor);
                outcome.replaced += usize::from(link.scale.is_none() && differs);
                // The annotation scale follows at the first link even when the
                // viewport has the right scale already.
                if differs || self.viewport_scale_handle(viewport) != Some(handle) {
                    changed = self.scale_viewport(viewport, factor, Some(handle));
                }
            }
        }
        let factor = wanted.map(|(_, factor)| factor);
        templates::set_link_scale(&mut self.session.document, viewport, factor) || changed
    }

    /// The scale object `name` and its paper units per model unit. `None` when
    /// the drawing has no such scale and the name does not read as one.
    fn view_template_scale(&mut self, name: &str) -> Option<(Handle, f64)> {
        // Asked first: `scale_handle_ensuring` gives a drawing without a scale
        // list the standard one, also for a name that is no scale.
        let listed = |(scale, _, _): &(String, f32, f64)| scale.eq_ignore_ascii_case(name);
        if !Self::is_ratio_scale_name(name) && !self.scale_list().iter().any(listed) {
            return None;
        }
        let handle = self.scale_handle_ensuring(name)?;
        let factor = match self.session.document.objects.get(&handle) {
            Some(document::objects::ObjectType::Scale(scale)) => self.effective_scale_factor(scale),
            _ => return None,
        };
        (factor > 1.0e-9).then_some((handle, factor))
    }

    /// Makes the scale `name` of an imported template here, when the drawing
    /// has none of that name and does not know it as a standard one.
    pub fn bring_view_template_scale(&mut self, name: &str, from: Option<&ImportedScale>) {
        let is = |label: &str| label.eq_ignore_ascii_case(name);
        if self.session.scale_object_handle(name).is_some()
            || self.default_scales().iter().any(|(label, _)| is(label))
        {
            return;
        }
        // A drawing without scales of its own names a standard one, of inches
        // or of millimetres; the other drawing can have the other set.
        let standard = || {
            let mut all = Self::DEFAULT_IMPERIAL_SCALES
                .iter()
                .chain(Self::DEFAULT_METRIC_SCALES);
            all.find(|(label, _)| is(label))
                .map(|(_, factor)| (1.0, 1.0 / factor))
        };
        let found = from.map(|scale| (scale.paper, scale.drawing));
        if let Some((paper, drawing)) = found.or_else(standard) {
            self.ensure_real_scale_list();
            self.add_scale(name, paper, drawing / self.default_scale_unit_factor());
        }
    }

    /// Sets the scale of the viewports of the template `id`, or leaves their
    /// scale free. Returns `None`, and changes nothing, for an unknown scale
    /// or template.
    pub fn set_view_template_scale(&mut self, id: i64, name: Option<&str>) -> Option<Outcome> {
        let scale = match name {
            Some(name) => {
                let (handle, _) = self.view_template_scale(name)?;
                match self.session.document.objects.get(&handle) {
                    Some(document::objects::ObjectType::Scale(scale)) => Some(scale.name.clone()),
                    _ => return None,
                }
            }
            None => None,
        };
        let mut all = templates::templates(&self.session.document);
        all.iter_mut().find(|template| template.id == id)?.scale = scale;
        templates::store(&mut self.session.document, &all);
        Some(self.update_view_template(id))
    }

    /// Where `viewport` differs from its template.
    pub fn view_template_exceptions(&self, viewport: Handle) -> Exceptions {
        let document = &self.session.document;
        let last = templates::link_of(document, viewport).and_then(|link| link.scale);
        Exceptions {
            layers: templates::exceptions(document, viewport),
            scale: match (last, self.viewport_effective_scale(viewport)) {
                (Some(last), Some(now)) => !same_scale(now, last),
                _ => false,
            },
        }
    }

    /// Takes `viewports` back to their templates.
    pub fn reset_view_template(&mut self, viewports: &[Handle]) -> Outcome {
        let mut outcome = Outcome::default();
        for &viewport in viewports {
            let scale = self.view_template_exceptions(viewport).scale;
            let one = templates::reset(&mut self.session.document, viewport);
            outcome.restyled.extend(one.restyled);
            let link = templates::link_of(&self.session.document, viewport);
            let last = link.as_ref().and_then(|link| link.scale).filter(|_| scale);
            if let (Some(link), Some(factor)) = (link, last) {
                let named = templates::templates(&self.session.document)
                    .into_iter()
                    .find(|template| template.id == link.template)
                    .and_then(|template| self.view_template_scale(&template.scale?));
                let annotation = named.filter(|(_, named)| same_scale(*named, factor));
                self.scale_viewport(viewport, factor, annotation.map(|(handle, _)| handle));
            }
            if scale || !one.changed.is_empty() {
                outcome.changed.push(viewport);
            }
        }
        self.redraw_view_template(&outcome);
        outcome
    }

    /// Redraws what the changed layers reach, as VPLAYER does.
    fn redraw_view_template(&mut self, outcome: &Outcome) {
        if outcome.changed.is_empty() {
            return;
        }
        let restyled: FxHashSet<Handle> = outcome.restyled.iter().copied().collect();
        if !restyled.is_empty() {
            let layers = self.session.document.layers.iter();
            let names: Vec<String> = layers
                .filter(|layer| restyled.contains(&layer.handle))
                .map(|layer| layer.name.clone())
                .collect();
            self.invalidate_layer_dependencies(&names);
        }
        self.invalidate_view_visibility();
    }

    /// A rule for each layer that `state` hides, or shows in another way than
    /// the layer's own.
    pub fn view_template_rules(&self, state: &LayerState) -> Vec<Rule> {
        let document = &self.session.document;
        let mut rules = Vec::new();
        for saved in &state.layers {
            let by_handle = |layer: &&document::tables::Layer| {
                !saved.layer_handle.is_null() && layer.handle == saved.layer_handle
            };
            let found = document.layers.iter().find(by_handle);
            let Some(layer) = found.or_else(|| document.layers.get(&saved.layer_name)) else {
                continue;
            };
            // Hidden system layers such as `*ADSK_CONSTRAINTS`: the name would
            // read as a pattern.
            if layer.name.contains(['*', '?']) {
                continue;
            }
            let has = |property| state.mask.contains(property);
            let hidden = (has(Mask::FROZEN) && saved.frozen) || (has(Mask::ON) && saved.off);
            let mut settings = Settings::default();
            if hidden {
                settings.frozen = Some(true);
            } else {
                if has(Mask::COLOR) && saved.color != layer.color {
                    settings.color = super::view::render::pack_layer_override_color(&saved.color);
                }
                if has(Mask::LINE_TYPE) && !saved.line_type.eq_ignore_ascii_case(&layer.line_type) {
                    settings.linetype = document
                        .line_types
                        .get(&saved.line_type)
                        .map(|linetype| linetype.handle);
                }
                if has(Mask::LINE_WEIGHT) && saved.line_weight != layer.line_weight {
                    settings.lineweight = Some(i32::from(saved.line_weight.value()));
                }
                let transparency = saved.transparency.filter(|_| has(Mask::TRANSPARENCY));
                if let Some(transparency) =
                    transparency.filter(|value| *value != layer.transparency)
                {
                    // The opacity byte under the "by alpha" method.
                    settings.transparency =
                        Some((0x0200_0000 | u32::from(255 - transparency.alpha())) as i32);
                }
            }
            if settings != Settings::default() {
                rules.push(Rule {
                    pattern: layer.name.clone(),
                    settings,
                });
            }
        }
        rules
    }
}
