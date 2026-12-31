//! The bodies of architectural and civil objects in views that do not look straight
//! down. A plan shows their lines alone, as the drawing does.

use ocs_model::entities::civil::civil_data;
use super::*;
use crate::entities::{arch, civil};
use super::off_plan::looks_different;
use rustc_hash::FxHashMap;

/// The bodies of one space, uncoloured, and what the views made of them.
#[derive(Default)]
pub(super) struct ArchBodies {
    /// The geometry epoch and the space they were built for.
    built_for: Option<(u64, Handle)>,
    sets: Arc<Vec<Placed>>,
    /// Those of the members of blocks, in the coordinates of their block.
    members: Arc<FxHashMap<Handle, Vec<Placed>>>,
    /// The mesh lists of the views, each with its own solids it extends.
    lists: Vec<ViewMeshes>,
}

/// A body, or the parts of one that look alike.
#[derive(Clone)]
struct Placed {
    of: Handle,
    paint: arch::Paint,
    set: MeshLodSet,
}

/// What has the colour of a part painted `paint` of `entity`.
fn painted(entity: &EntityType, paint: &arch::Paint) -> EntityType {
    let own = entity.common();
    let mut part = document::entities::Line::default();
    part.common.handle = own.handle;
    part.common.owner_handle = own.owner_handle;
    part.common.layer = paint.layer.clone().unwrap_or_else(|| own.layer.clone());
    part.common.color = paint.color.unwrap_or(own.color);
    part.common.transparency = own.transparency;
    if paint.color.is_none() {
        part.common.color_book_handle = own.color_book_handle;
    }
    EntityType::Line(part)
}

struct ViewMeshes {
    solids: Arc<MeshList>,
    viewport: Handle,
    frozen: u64,
    /// Colour 7 follows the background.
    background: [u32; 4],
    all: Arc<MeshList>,
}

impl Scene {
    /// The meshes a view draws: `solids`, and the bodies of walls, doors,
    /// windows, multi-view blocks and civil objects unless `camera` looks at
    /// the plan.
    pub(super) fn with_arch_bodies(
        &self,
        solids: Arc<MeshList>,
        camera: &view::camera::Camera,
        viewport: Handle,
        frozen: &HashSet<Handle>,
    ) -> Arc<MeshList> {
        if Self::plan_rect_of(camera, 1.0).is_some() {
            return solids;
        }
        let block = self.content_render_block_handle();
        let built_for = Some((self.epochs.geometry_epoch, block));
        if self.caches.arch_bodies.borrow().built_for != built_for {
            let sets = Arc::new(self.arch_body_sets(block));
            let members = Arc::new(self.arch_member_sets());
            *self.caches.arch_bodies.borrow_mut() = ArchBodies { built_for, sets, members, lists: Vec::new() };
        }
        let (sets, members) = {
            let cache = self.caches.arch_bodies.borrow();
            (Arc::clone(&cache.sets), Arc::clone(&cache.members))
        };
        if sets.is_empty() && members.is_empty() {
            return solids;
        }
        let frozen_sig = Self::frozen_layers_sig(frozen);
        let background = self.current_bg().map(f32::to_bits);
        let known = |list: &&ViewMeshes| {
            Arc::ptr_eq(&list.solids, &solids)
                && (list.viewport, list.frozen, list.background) == (viewport, frozen_sig, background)
        };
        if let Some(list) = self.caches.arch_bodies.borrow().lists.iter().find(known) {
            return Arc::clone(&list.all);
        }
        let shown = sets.iter().filter_map(|Placed { of: handle, paint, set }| {
            let entity = self.session.document.get_entity(*handle)?;
            let common = entity.common();
            let visible = self.mesh_entity_visible(*handle)
                && !self.entity_layer_frozen_in(*handle, &common.layer, Some(frozen))
                && self.belongs_to_visible_block(*handle, common.owner_handle, block);
            visible.then(|| {
                let viewport = (!viewport.is_null()).then_some(viewport);
                let part = painted(entity, paint);
                let mut color = view::render::render_style_for_viewport(&self.session.document, &part, viewport).0;
                if self.visibility_revealed(*handle) {
                    color = cache::block_cache::fade_toward_bg(color, self.current_bg());
                }
                let mut set = set.clone();
                set.edge_color = Some(view::render::adapt_to_bg(color, self.current_bg()));
                set.instance_color = Some(color);
                for mesh in &mut set.lods {
                    mesh.color = color;
                }
                set
            })
        });
        let in_blocks = self.arch_bodies_in_blocks(block, frozen, (!viewport.is_null()).then_some(viewport), &members);
        let all: Arc<MeshList> = Arc::new(
            solids.iter().cloned().chain(shown.chain(in_blocks).map(Arc::new)).collect(),
        );
        let mut cache = self.caches.arch_bodies.borrow_mut();
        // A few views draw at a time; older lists are of views that are gone.
        if cache.lists.len() >= 16 {
            cache.lists.remove(0);
        }
        cache.lists.push(ViewMeshes { solids, viewport, frozen: frozen_sig, background, all: Arc::clone(&all) });
        all
    }

    /// The bodies of `members` where the references in `block` place them, as
    /// `instanced_block_meshes` places the solids in blocks.
    fn arch_bodies_in_blocks(
        &self,
        block: Handle,
        frozen: &HashSet<Handle>,
        viewport: Option<Handle>,
        members: &FxHashMap<Handle, Vec<Placed>>,
    ) -> Vec<MeshLodSet> {
        let mut out = Vec::new();
        if members.is_empty() {
            return out;
        }
        let document = &self.session.document;
        let depth_map = self.draw_depth_map();
        let reveal = self.visibility_reveal_handles();
        let graph = render_graph::RenderSceneGraph::new(
            document,
            Some(frozen),
            viewport.map_or_else(|| self.displayed_annotation_scale_handle(), |viewport| self.viewport_scale_handle(viewport)),
            false,
            depth_map.as_ref(),
        )
        .with_refedit_placements(&self.caches.refedit_placements)
        .with_visibility_reveal(&reveal)
        .with_layer_walk(self.render_space_layer_walk(block, viewport))
        .with_annotation_scale(self.display_settings.annotation_scale)
        .with_viewport(viewport);
        let mut memo = std::collections::HashMap::new();
        let mut cut_solids = model::mesh_cut::CutSolids::default();
        graph.walk_root(
            self.render_scene_root(block),
            |entity, context| {
                (context.is_instanced() || !self.entity_temporarily_hidden(entity.common().handle))
                    && render_graph::member_leads_to_kind(document, entity, &mut memo, &|entity| looks_different(document, entity))
            },
            |entity, context| {
                let handle = entity.common().handle;
                let Some(parts) = members.get(&handle).filter(|_| context.is_instanced()) else {
                    return;
                };
                let inherit = self.mesh_inherit_for_path(&context.insert_path);
                let layer: Arc<str> = Arc::from(context.effective_layer(&entity.common().layer));
                for Placed { paint, set, .. } in parts {
                    let Some(set) = cut_solids.shown(set, context) else {
                        continue;
                    };
                    let mut placed = transform_block_mesh_lod_set(set, &context.transform);
                    let mut color = self
                        .block_mesh_override_color(&painted(entity, paint), handle, inherit.as_ref(), 1.0)
                        .or(set.instance_color)
                        .unwrap_or([1.0; 4]);
                    if self.visibility_revealed(context.root_handle) {
                        color = cache::block_cache::fade_toward_bg(color, self.current_bg());
                    }
                    placed.instance_color = Some(color);
                    placed.edge_color = Some(color);
                    placed.edge_weight_px =
                        Some(context.style_for(document, &painted(entity, paint)).3);
                    placed.instance_handle = Some(context.root_handle);
                    placed.instance_path = context.insert_handles();
                    placed.effective_layer = Some(Arc::clone(&layer));
                    out.push(placed);
                }
            },
        );
        out
    }

    fn arch_body_sets(&self, block: Handle) -> Vec<Placed> {
        let document = &self.session.document;
        let Some(record) = document.block_records.iter().find(|record| record.handle == block) else {
            return Vec::new();
        };
        self.arch_sets_of(record.entity_handles.iter().copied())
    }

    /// The bodies of the objects in block definitions.
    fn arch_member_sets(&self) -> FxHashMap<Handle, Vec<Placed>> {
        let records = self.session.document.block_records.iter();
        let blocks = records.filter(|record| !record.is_model_space() && !record.is_paper_space());
        let mut members: FxHashMap<Handle, Vec<Placed>> = FxHashMap::default();
        for mut part in self.arch_sets_of(blocks.flat_map(|record| record.entity_handles.iter().copied())) {
            let parts = members.entry(part.of).or_default();
            // Placements are told apart by the handle of their source alone:
            // each part of an object is a source of its own.
            part.set.prepare_instance_source(Handle::new(part.of.value() | (parts.len() as u64) << 48));
            // The colour a placement keeps when its block does not give one.
            if let Some(entity) = self.session.document.get_entity(part.of) {
                let entity = painted(entity, &part.paint);
                let color = view::render::render_style_for_viewport(&self.session.document, &entity, None).0;
                part.set.instance_color = Some(view::render::adapt_to_bg(color, self.current_bg()));
            }
            parts.push(part);
        }
        members
    }

    fn arch_sets_of(&self, handles: impl Iterator<Item = Handle>) -> Vec<Placed> {
        let document = &self.session.document;
        // References of one definition share the mesh of its block.
        let mut blocks: FxHashMap<String, Option<MeshLodSet>> = FxHashMap::default();
        let mut sets = Vec::new();
        let look = std::cell::OnceCell::new();
        for handle in handles {
            let Some(entity) = document.get_entity(handle).filter(|entity| looks_different(document, entity)) else { continue };
            if let Some(data) = civil_data(entity) {
                sets.extend(civil::bodies(data, handle.value(), document).into_iter().filter_map(|(paint, body)| {
                    Some(Placed { of: handle, paint, set: body_set(handle, &body)? })
                }));
                continue;
            }
            if let Some(insert) = arch::model_block(entity, document) {
                let set = blocks
                    .entry(insert.block_name.clone())
                    .or_insert_with(|| body_set(handle, &arch::block_body(document, &insert.block_name)?))
                    .as_ref()
                    .map(|set| {
                        let mut placed = transform_block_mesh_lod_set(set, &insert.get_transform());
                        placed.instance_handle = Some(handle);
                        placed
                    });
                sets.extend(set.map(|set| Placed { of: handle, paint: arch::Paint::default(), set }));
            } else {
                sets.extend(arch::bodies(entity, document, look.get_or_init(|| arch::Look::new(document, None))).into_iter().filter_map(|(paint, body)| {
                    Some(Placed { of: handle, paint, set: body_set(handle, &body)? })
                }));
            }
        }
        sets
    }
}

/// The mesh of `body`, each face shaded flat.
fn body_set(handle: Handle, body: &arch::Body) -> Option<MeshLodSet> {
    let faces = body.triangles.iter().filter_map(|&[a, b, c]| {
        let normal = (b - a).cross(c - a).try_normalize()?.as_vec3().to_array();
        Some(([a, b, c].map(|p| p.to_array()), [normal; 3]))
    });
    let (corners, normals): (Vec<_>, Vec<_>) = faces.unzip();
    if corners.is_empty() {
        return None;
    }
    let vertices: Vec<[f64; 3]> = corners.into_iter().flatten().collect();
    let indices = (0..u32::try_from(vertices.len()).ok()?).collect();
    let model = convert::solid3d_tess::finalize_mesh(
        handle.value().to_string(),
        vertices,
        normals.into_iter().flatten().collect(),
        indices,
        Vec::new(),
        Vec::new(),
        [1.0; 4],
        None,
    );
    let mut set = MeshLodSet::from_lods(vec![model]);
    for edge in &body.edges {
        let points = edge.map(|p| p.to_array());
        crate::entities::mesh::append_feature_edge(&mut set.edge_verts, &mut set.edge_verts_low, &points, 0, 1);
    }
    Some(set)
}
