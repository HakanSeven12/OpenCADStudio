//! The point clouds a view draws.

use super::*;

pub fn is_point_cloud(entity: &EntityType) -> bool {
    matches!(
        entity,
        EntityType::Extended(extended)
            if matches!(extended.data, document::entities::ExtendedEntityData::PointCloudEx(_))
    )
}

/// A point cloud whose Locked property is set: edits leave it alone.
pub fn is_locked_point_cloud(entity: &EntityType) -> bool {
    matches!(
        entity,
        EntityType::Extended(extended)
            if matches!(&extended.data, document::entities::ExtendedEntityData::PointCloudEx(data) if data.locked)
    )
}

impl Scene {
    /// Each point cloud the content of `target_block` shows, through blocks,
    /// with the `frozen` layers and the objects hidden for now left out:
    /// its handle, its data, the colour Object Color stylization draws it
    /// in, and the block's transform when it is in one.
    pub(super) fn each_point_cloud(
        &self,
        target_block: Handle,
        frozen: &HashSet<Handle>,
        layer_walk: Option<&HashSet<Handle>>,
        mut found: impl FnMut(Handle, &document::entities::PointCloudExData, [u8; 3], Option<&document::types::Transform>),
    ) {
        let depths = crate::scene::slot_table::DrawDepthMap::default();
        let visibility_reveal = self.visibility_reveal_handles();
        let graph = render_graph::RenderSceneGraph::new(
            &self.session.document,
            (!frozen.is_empty()).then_some(frozen),
            None,
            true,
            &depths,
        )
        .with_refedit_placements(&self.caches.refedit_placements)
        .with_visibility_reveal(&visibility_reveal)
        .with_layer_walk(layer_walk);
        graph.walk_root(
            self.render_scene_root(target_block),
            |entity, context| {
                context.is_instanced()
                    || !self.entity_temporarily_hidden(entity.common().handle)
            },
            |entity, context| {
                let EntityType::Extended(extended) = entity else {
                    return;
                };
                let document::entities::ExtendedEntityData::PointCloudEx(data) = &extended.data
                else {
                    return;
                };
                let transform = context.is_instanced().then_some(&context.transform);
                // Object Color stylization draws the cloud in its own colour.
                let common = entity.common();
                let color = if matches!(common.color, document::types::Color::ByLayer) {
                    self.session.document
                        .layers
                        .get(&common.layer)
                        .map(|layer| layer.color)
                        .unwrap_or(common.color)
                } else {
                    common.color
                };
                let object_color = color.rgb().map_or([255; 3], |_| {
                    let [r, g, b, _] = crate::display::tess_util::aci_to_rgba(&color);
                    [r, g, b].map(|c| (c * 255.0).round() as u8)
                });
                found(common.handle, data, object_color, transform);
            },
        );
    }

    /// The point clouds model space shows, as they are shown (place, crops,
    /// hidden scans, colours), for reading every one of their points apart
    /// from the drawing. A cloud whose file is not found is left out.
    pub fn point_cloud_views(&self) -> Vec<crate::scene::model::point_cloud::CloudView> {
        use crate::scene::model::point_cloud;
        let mut views = Vec::new();
        if !self.has_point_cloud_definition() {
            return views;
        }
        let model = self.model_space_block_handle();
        let layer_walk = self.render_space_layer_walk(model, None);
        self.each_point_cloud(model, &HashSet::default(), layer_walk, |_, data, object_color, transform| {
            views.extend(point_cloud::CloudView::of(&self.session.document, data, object_color, transform, &point_cloud::hidden(data)));
        });
        views
    }

    /// Point clouds of the model content, with a content viewport's frozen
    /// layers removed. The paper sheet shows none. The set is rebuilt per
    /// geometry epoch; unchanged clouds keep their placed points (and GPU
    /// buffers) by key.
    /// `view` tells the views apart (each has its own focus) and `focus` is
    /// what it shows: while the view moves the last set stays, and once it
    /// settles the points in view get most of the budget (#4705). `concealed`
    /// are the clouds this view alone does not show, and `look` how it shows
    /// the others.
    #[allow(clippy::too_many_arguments)]
    pub fn point_clouds_for_viewport(
        &self,
        viewport: Handle,
        frozen: &HashSet<Handle>,
        paper_sheet: bool,
        view: u64,
        concealed: &hidden_clouds::HiddenClouds,
        look: &cloud_look::CloudLook,
        focus: Option<crate::scene::model::point_cloud::ViewFocus>,
    ) -> Arc<crate::scene::model::point_cloud::PointCloudSet> {
        use crate::scene::model::point_cloud;
        static EMPTY: std::sync::OnceLock<Arc<point_cloud::PointCloudSet>> =
            std::sync::OnceLock::new();
        let empty = || Arc::clone(EMPTY.get_or_init(Default::default));
        if paper_sheet {
            // Nor has it points to snap to.
            self.caches.point_cloud_cache.borrow_mut().retain(|kept, _| kept.2 != view);
            return empty();
        }
        let target_block = self.content_render_block_handle();
        let layer_walk =
            self.render_space_layer_walk(target_block, (!viewport.is_null()).then_some(viewport));
        // Viewports sharing a frozen set only share the build when the walk
        // matches too: the active (walked) viewport must not leak its set.
        let key = (
            target_block,
            Self::frozen_layers_sig(frozen) ^ Self::layer_walk_sig(layer_walk),
            view,
            Arc::clone(concealed),
            look.stamp(),
        );
        let previous = self.caches.point_cloud_cache.borrow().get(&key).cloned();
        let now = (self.epochs.geometry_epoch, point_cloud::detail::arrivals());
        if let Some((then, shown, arc)) = &previous {
            if then.0 == now.0 && ((then, shown) == (&now, &focus) || self.navigating_lod()) {
                return Arc::clone(arc);
            }
        }
        let arc = if self.has_point_cloud_definition() {
            let mut clouds = Vec::new();
            let mut entities = Vec::new();
            self.each_point_cloud(target_block, frozen, layer_walk, |handle, data, object_color, transform| {
                if concealed.contains(&handle) && !look.moved.contains_key(&handle) {
                    return;
                }
                let placed =
                    look.placed(&self.session.document, handle, data, object_color, transform, focus.as_ref());
                if let Some(cloud) = placed {
                    clouds.push(cloud);
                    entities.push(handle);
                }
            });
            if clouds.is_empty() {
                empty()
            } else {
                Arc::new(point_cloud::PointCloudSet {
                    point_size: point_cloud::point_size(&self.session.document),
                    clouds,
                    entities,
                })
            }
        } else {
            empty()
        };
        // The same clouds again (a move that kept their samples) keep the
        // set, so the view is not drawn again for nothing.
        let arc = match previous {
            Some((then, _, old))
                if then.0 == now.0
                    && old.point_size == arc.point_size
                    && old.entities == arc.entities
                    && old.clouds.iter().map(|c| c.key).eq(arc.clouds.iter().map(|c| c.key)) =>
            {
                old
            }
            _ => arc,
        };
        let mut cache = self.caches.point_cloud_cache.borrow_mut();
        // A view keeps the points of the clouds it shows now, not those of
        // every choice made in it.
        cache.retain(|kept, _| (kept.0, kept.2) != (key.0, key.2) || (&kept.3, kept.4) == (&key.3, key.4));
        cache.insert(key, (now, focus, Arc::clone(&arc)));
        arc
    }

    /// Wireframe 2D draws no cloud points: each shown cloud whose file is
    /// found draws its extents box and a message instead, unless
    /// POINTCLOUD2DVSDISPLAY is 1. The `concealed` clouds are not shown in
    /// this view.
    // ponytail: model-space clouds only, rebuilt per frame; cache by epoch if
    // drawings with many clouds make it show.
    pub fn point_cloud_2d_wires(&self, concealed: &hidden_clouds::HiddenClouds) -> Vec<WireModel> {
        use crate::scene::model::point_cloud::{resolve_source, setting, setting_value};
        if !self.has_point_cloud_definition()
            || setting("POINTCLOUD2DVSDISPLAY")
                .is_some_and(|s| setting_value(&self.session.document, s) == 1)
        {
            return Vec::new();
        }
        let mut wires = Vec::new();
        for entity in self.session.document.entities() {
            let EntityType::Extended(extended) = entity else {
                continue;
            };
            let document::entities::ExtendedEntityData::PointCloudEx(data) = &extended.data else {
                continue;
            };
            let common = entity.common();
            if self.display_entity_invisible(common)
                || concealed.contains(&common.handle)
                || self.entity_temporarily_hidden(common.handle)
                || self
                    .session.document
                    .layers
                    .get(&common.layer)
                    .is_some_and(|layer| layer.is_off() || layer.is_frozen())
                || self.layer_walk_hidden(self.session.document.layers.get(&common.layer))
                || resolve_source(&self.session.document, data).is_none()
            {
                continue;
            }
            let color = if matches!(common.color, document::types::Color::ByLayer) {
                self.session.document
                    .layers
                    .get(&common.layer)
                    .map(|layer| layer.color)
                    .unwrap_or(common.color)
            } else {
                common.color
            };
            let [r, g, b, _] = if color.rgb().is_some() {
                crate::display::tess_util::aci_to_rgba(&color)
            } else {
                [1.0; 4]
            };
            wires.push(WireModel::solid_f64(
                common.handle.value().to_string(),
                crate::entities::extended::point_cloud_2d_style_lines(data),
                [
                    r,
                    g,
                    b,
                    1.0,
                ],
                false,
            ));
        }
        wires
    }
}
