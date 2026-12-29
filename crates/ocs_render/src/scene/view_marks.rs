//! Keeps the titles, the scale bars and the detail circles of layout viewports
//! (`entities::view_mark`) in step with the viewports they belong to.

use document::{EntityType, Handle};
use glam::DVec2;
use rustc_hash::FxHashSet;

use super::viewport_areas::scale_text;
use super::{ChangeKind, Scene};
use crate::entities::units::conversion_factor;
use crate::entities::view_mark::{self, Kind, Mark, Units};

/// What the session keeps for the titles and the scale bars.
#[derive(Default)]
pub struct ViewMarks {
    /// What the user has to be told after an edit.
    pub notices: Vec<String>,
    /// A camera move of one viewport is being published on its own
    /// (`Scene::notify_viewport_camera_changed`); the marks follow after it.
    pub(super) wait: bool,
}

impl Scene {
    /// The paper units one model unit takes in `viewport`; `None` where the
    /// view has no single scale: in perspective, or tilted so that lengths
    /// on the ground are foreshortened. A plan and an elevation have one.
    pub fn viewport_true_scale(&self, viewport: Handle) -> Option<f64> {
        let Some(EntityType::Viewport(vp)) = self.session.document.get_entity(viewport) else {
            return None;
        };
        let direction = vp.view_direction;
        let length = (direction.x.powi(2) + direction.y.powi(2) + direction.z.powi(2)).sqrt();
        let up = if length > 0.0 {
            (direction.z / length).abs()
        } else {
            1.0
        };
        if vp.status.perspective || (up > 1e-6 && up < 1.0 - 1e-6) {
            return None;
        }
        self.viewport_effective_scale(viewport)
            .filter(|scale| scale.is_finite() && *scale > 0.0)
    }

    /// The scale of `viewport` as its title shows it: the name of the listed
    /// scale it is at, else the ratio.
    pub fn viewport_scale_words(&self, viewport: Handle) -> String {
        let Some(scale) = self.viewport_true_scale(viewport) else {
            return crate::t!("Not to scale").into_owned();
        };
        let at = |listed: f64| (listed - scale).abs() <= 1e-6 * scale;
        // Two listed scales can be the same one ("1:100" and "1 = 100"): the
        // one that was picked goes first. The nearest one alone is not enough.
        let picked = self
            .viewport_scale_handle(viewport)
            .and_then(|handle| match self.session.document.objects.get(&handle) {
                Some(document::objects::ObjectType::Scale(one)) => Some(one),
                _ => None,
            })
            .filter(|one| at(self.effective_scale_factor(one)));
        if let Some(one) = picked {
            return one.name.clone();
        }
        self.mview_scales()
            .into_iter()
            .find(|(_, listed)| at(*listed))
            .map_or_else(
                || scale_text(scale / self.default_scale_unit_factor()),
                |(name, _)| name,
            )
    }

    /// The metres of the model that one paper unit shows in `viewport`. A
    /// drawing without a unit is read as its standard scales read it.
    fn viewport_ground(&self, viewport: Handle) -> Option<f64> {
        let scale = self.viewport_true_scale(viewport)?;
        let units = self.session.document.header.insertion_units;
        let metres = conversion_factor(units, 6)
            .filter(|metres| units != 0 && metres.is_finite() && *metres > 0.0)
            .unwrap_or(if self.session.prefers_imperial_scales() == Some(true) {
                0.0254
            } else {
                0.001
            });
        Some(metres / scale)
    }

    /// The scale bar of `viewport` nearest to `target` paper units.
    pub fn viewport_bar(
        &self,
        viewport: Handle,
        target: f64,
        units: Units,
    ) -> Option<view_mark::Reading> {
        view_mark::read_bar(target, self.viewport_ground(viewport)?, units)
    }

    /// The titles and bars that follow one of `viewports`, on its layout.
    fn marks_of(&self, viewports: &FxHashSet<Handle>) -> Vec<(Handle, Mark)> {
        let document = &self.session.document;
        let mut found = Vec::new();
        for entity in document.entities() {
            let EntityType::Insert(insert) = entity else {
                continue;
            };
            if let Some(mark) = Mark::of(insert).filter(|mark| mark.follows(|one| viewports.contains(one)))
            {
                found.push((insert.common.handle, mark));
            }
        }
        found
    }

    /// Brings the titles and the bars up to date with `changes` and returns
    /// what that changed. A name typed into a title becomes the name of its
    /// viewport.
    pub fn refresh_view_marks(
        &mut self,
        changes: &[(Handle, ChangeKind)],
    ) -> Vec<(Handle, ChangeKind)> {
        // Most drawings have none, and pay one lookup.
        if self.view_marks.wait || !self.session.document.app_ids.contains(view_mark::APP) {
            return Vec::new();
        }
        let mut viewports: FxHashSet<Handle> = FxHashSet::default();
        let mut removed: FxHashSet<Handle> = FxHashSet::default();
        let mut own: Vec<(Handle, Mark)> = Vec::new();
        for &(handle, kind) in changes {
            match self.session.document.get_entity(handle) {
                _ if matches!(kind, ChangeKind::Removed) => {
                    removed.insert(handle);
                }
                Some(EntityType::Viewport(_)) => {
                    viewports.insert(handle);
                }
                Some(EntityType::Insert(insert)) => {
                    own.extend(Mark::of(insert).map(|mark| (handle, mark)));
                }
                _ => {}
            }
        }
        if !removed.is_empty() {
            let left = self.marks_of(&removed).len();
            if left > 0 {
                self.view_marks.notices.push(
                    crate::tf!(
                        "View titles or scale bars that no longer follow a viewport: {left}."
                    )
                    .into_owned(),
                );
            }
        }
        let mut result = Vec::new();
        for (handle, mark) in &own {
            // The viewport's own edit goes first: its new name is the one.
            if mark.kind == Kind::Title && !viewports.contains(&mark.viewport) {
                result.extend(self.take_typed_name(*handle, mark.viewport));
            }
        }
        viewports.extend(result.iter().map(|(viewport, _)| *viewport));
        let mut marks = if viewports.is_empty() {
            Vec::new()
        } else {
            self.marks_of(&viewports)
        };
        for one in own {
            if !marks.iter().any(|(handle, _)| *handle == one.0) {
                marks.push(one);
            }
        }
        for (handle, mark) in marks {
            if self.refresh_view_mark(handle, mark) {
                result.push((handle, ChangeKind::Modified));
            }
        }
        result
    }

    /// Every title and bar of the drawing, for a scale that another program
    /// changed. Returns how many were out of date.
    pub fn refresh_all_view_marks(&mut self) -> usize {
        // An undo asks too: a drawing without any must not be walked for it.
        if !self.session.document.app_ids.contains(view_mark::APP) {
            return 0;
        }
        let all: Vec<_> = self
            .session
            .document
            .entities()
            .filter_map(|entity| match entity {
                EntityType::Insert(insert) => Some(Mark::of(insert)?.viewport),
                _ => None,
            })
            .filter(|viewport| self.session.document.get_entity(*viewport).is_some())
            .map(|viewport| (viewport, ChangeKind::Modified))
            .collect();
        let changed = self.refresh_view_marks(&all);
        if !changed.is_empty() {
            self.bump_entities(&changed);
        }
        changed.len()
    }

    /// Gives `viewport` the name that its title `insert` shows.
    fn take_typed_name(
        &mut self,
        insert: Handle,
        viewport: Handle,
    ) -> Option<(Handle, ChangeKind)> {
        let document = &self.session.document;
        let Some(EntityType::Insert(title)) = document.get_entity(insert) else {
            return None;
        };
        let same_layout = document.get_entity(viewport).is_some_and(|entity| {
            matches!(entity, EntityType::Viewport(_))
                && entity.common().owner_handle == title.common.owner_handle
        });
        let typed = view_mark::attribute_value(title, view_mark::TITLE_TAG)?;
        if !same_layout
            || view_mark::viewport_name(document, viewport) == view_mark::clean_name(typed)
        {
            return None;
        }
        let typed = typed.to_string();
        let before = self.session.document.get_entity_arc(viewport);
        self.record_undo_before(viewport, before);
        view_mark::set_viewport_name(&mut self.session.document, viewport, &typed);
        Some((viewport, ChangeKind::Modified))
    }

    /// The circle round the part of the model that `detail` shows enlarged: its
    /// centre and radius on the sheet, where it lies on the viewport `parent`,
    /// or in the model without one. `None` where the two views do not look the
    /// same way, or the detail is not on the parent's sheet.
    pub fn detail_circle(&self, detail: Handle, parent: Option<Handle>) -> Option<(DVec2, f64)> {
        let document = &self.session.document;
        let Some(EntityType::Viewport(vp)) = document.get_entity(detail) else {
            return None;
        };
        let radius = vp.width.min(vp.height) / 2.0;
        let shown = self.viewport_frame(detail)?;
        let centre = shown.paper_to_model(shown.paper_center.extend(0.0));
        let radius = radius / shown.scale;
        let (centre, radius) = match parent {
            Some(parent) => {
                let owner = document.get_entity(parent)?.common().owner_handle;
                let frame = self.viewport_frame(parent)?;
                let turned = frame.plan.to_cols_array();
                let same = shown
                    .plan
                    .to_cols_array()
                    .iter()
                    .zip(&turned)
                    .all(|(a, b)| (a - b).abs() < 1e-9);
                if owner != vp.common.owner_handle || !same {
                    return None;
                }
                let on_sheet = frame.model_to_paper(centre).truncate();
                (on_sheet, radius * frame.scale)
            }
            None if shown.is_plan() => (centre.truncate(), radius),
            None => return None,
        };
        (centre.is_finite() && radius.is_finite() && radius > 0.0).then_some((centre, radius))
    }

    /// Whether the circle `handle` of the detail viewport `detail` changed.
    fn refresh_detail_circle(
        &mut self,
        handle: Handle,
        before: std::sync::Arc<EntityType>,
        detail: Handle,
        parent: Option<Handle>,
    ) -> bool {
        let EntityType::Insert(old) = before.as_ref() else {
            return false;
        };
        let owner = |handle: Handle| {
            let entity = self.session.document.get_entity(handle);
            entity.map(|entity| entity.common().owner_handle)
        };
        // A layout copied into a block: the link is not one to follow.
        let space = match parent {
            Some(parent) => owner(parent),
            None => Some(self.model_space_block_handle()),
        };
        if space != Some(old.common.owner_handle) {
            return false;
        }
        let Some((centre, radius)) = self.detail_circle(detail, parent) else {
            return false;
        };
        let near = |a: f64, b: f64| (a - b).abs() <= 1e-9 * (1.0 + b.abs());
        if near(old.insert_point.x, centre.x)
            && near(old.insert_point.y, centre.y)
            && near(old.x_scale(), radius)
            && near(old.y_scale(), radius)
        {
            return false;
        }
        let mut insert = old.clone();
        view_mark::place_circle(&mut insert, centre, radius);
        self.record_undo_before(handle, Some(before.clone()));
        if let Some(EntityType::Insert(slot)) = self.session.document.get_entity_mut(handle) {
            *slot = insert;
        }
        true
    }

    /// Whether the title or bar `handle` changed.
    fn refresh_view_mark(&mut self, handle: Handle, mark: Mark) -> bool {
        let document = &self.session.document;
        let Some(before) = document.get_entity_arc(handle) else {
            return false;
        };
        let EntityType::Insert(old) = before.as_ref() else {
            return false;
        };
        if let Kind::Detail { parent } = mark.kind {
            return self.refresh_detail_circle(handle, before.clone(), mark.viewport, parent);
        }
        // A layout copied into a block, or a viewport on another sheet: the
        // link is not one to follow.
        let follows = document.get_entity(mark.viewport).is_some_and(|entity| {
            matches!(entity, EntityType::Viewport(_))
                && entity.common().owner_handle == old.common.owner_handle
        });
        if !follows {
            return false;
        }
        let mut insert = old.clone();
        let mut kind = mark.kind;
        match &mut kind {
            Kind::Title => {
                let name = view_mark::viewport_name(document, mark.viewport);
                view_mark::set_attribute(&mut insert, view_mark::TITLE_TAG, &name);
                let scale = self.viewport_scale_words(mark.viewport);
                view_mark::set_attribute(&mut insert, view_mark::SCALE_TAG, &scale);
            }
            Kind::Bar {
                units,
                target,
                length,
            } => {
                let drawn = insert.x_scale();
                if (drawn.abs() - *length).abs() > 1e-6 * length.abs() {
                    // The user scaled the bar: that is the size it aims at.
                    *target = drawn.abs();
                }
                let labels = match self.viewport_bar(mark.viewport, *target, *units) {
                    Some(bar) => {
                        view_mark::stretch_bar(&mut insert, bar.length.copysign(drawn));
                        bar.labels
                    }
                    // No length on this bar would be true.
                    None => [
                        String::new(),
                        crate::t!("Not to scale").into_owned(),
                        String::new(),
                    ],
                };
                *length = insert.x_scale().abs();
                for (tag, label) in view_mark::BAR_TAGS.iter().zip(&labels) {
                    view_mark::set_attribute(&mut insert, tag, label);
                }
            }
            // Placed above.
            Kind::Detail { .. } => {}
        }
        let relinked = kind != mark.kind;
        if insert == *old && !relinked {
            return false;
        }
        self.record_undo_before(handle, Some(before.clone()));
        let document = &mut self.session.document;
        if let Some(EntityType::Insert(slot)) = document.get_entity_mut(handle) {
            *slot = insert;
        }
        if relinked {
            Mark { kind, ..mark }.write(document, handle);
        }
        // Centred numbers start elsewhere when their digits change.
        crate::entities::text_start::follow_new_values(document, &[(handle, before)]);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::{AttributeEntity, Insert, Viewport};
    use document::types::Vector3;

    /// A wheel zoom is an edit at each step: with the title in the same edit
    /// as the camera, each one would draw the whole model again.
    #[test]
    fn a_zoom_draws_the_title_again_and_not_the_view() {
        let mut scene = Scene::new();
        let mut viewport = Viewport::new();
        viewport.width = 120.0;
        viewport.height = 80.0;
        viewport.view_height = 40.0;
        let viewport = scene.add_entity(EntityType::Viewport(Box::new(viewport)));
        scene.define_block_raw(
            view_mark::TITLE_BLOCK,
            Vector3::ZERO,
            view_mark::title_block(),
        );
        let mut insert = Insert::new(view_mark::TITLE_BLOCK, Vector3::ZERO);
        insert.attributes = view_mark::title_block()
            .iter()
            .filter_map(|entity| match entity {
                EntityType::AttributeDefinition(definition) => {
                    Some(AttributeEntity::from_definition(definition, None))
                }
                _ => None,
            })
            .collect();
        let title = scene.add_entity(EntityType::Insert(Box::new(insert)));
        let kind = Kind::Title;
        Mark { viewport, kind }.write(&mut scene.session.document, title);
        scene.session.active_viewport = Some(viewport);
        let start = scene.epochs.geometry_epoch;
        scene.begin_undo_recording();

        scene.zoom_active_viewport(1.0, None);

        assert_eq!(
            scene.replay_spatial_changes_since(start),
            Some(vec![(title, ChangeKind::Modified)])
        );
        let recorded = scene.session.take_undo_recording().unwrap();
        assert!(recorded.before.contains_key(&title), "an undo restores it");
        let Some(EntityType::Insert(insert)) = scene.session.document.get_entity(title) else {
            panic!("the title is still there");
        };
        let shown = view_mark::attribute_value(insert, view_mark::SCALE_TAG);
        assert_eq!(shown, Some(scene.viewport_scale_words(viewport).as_str()));
    }
}
