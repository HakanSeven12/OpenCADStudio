pub use crate::entities::names::valid_block_name;
pub use crate::entities::common::sanitized_table_name;
pub use crate::perf::OpenTimings;
// Scene modules grouped by role:
//   convert — DXF/ACIS entities → solids & tessellated geometry
//   text    — LFF stroke + TrueType font engines and shaping
//   model   — per-entity GPU render models (wire, hatch, mesh, image, object)
//   pick    — hit-testing, selection, grips, spatial index, xclip
//   view    — camera, transforms, viewport, render pipeline driver
//   cache   — block-definition and property caches
pub mod analysis;
pub mod view_spec;
pub use point_table::WireSet;
pub use view_spec::ViewSpec;
pub use ocs_session::annotative;
pub use ocs_session::{is_face_part, PickedBoundary, SubModes, SUB_PART_EDGE, SUB_PART_VERTEX};
mod arch_bodies;
mod off_plan;
pub mod assoc_array;
pub mod assoc_array_grips;
pub mod auto_constrain;
mod backdrop;
pub mod block_action_bars;
pub mod block_actions;
pub mod block_alignment;
pub mod block_authoring;
pub mod block_basepoint;
pub mod block_construction;
pub mod block_distance_parameter;
pub mod block_grips;
pub mod block_lookup;
pub use ocs_session::block_metadata;
pub mod block_orientation_parameter;
pub mod block_parameter_properties;
pub mod block_parameters_manager;
pub mod block_point_parameter;
pub mod block_properties_table;
pub mod block_service;
pub mod block_visibility;
pub use crate::entities::bounds;
pub mod bricscad_parameters;
pub mod cache;
pub mod compare;
pub mod convert;
pub mod creation_style;
pub mod frame;
mod image_bind;
pub mod cloud_look;
pub mod cloud_snap;
mod views_aside;
pub mod hidden_clouds;
pub use crate::entities::hyperlink;
pub mod linetype_service;
pub mod live_map;
pub mod model;
pub mod parts;
pub mod pick;
pub mod pipeline;
pub mod plot_edges;
mod plot_hiding;
mod raised;
pub mod raster_reseed;
#[cfg(not(target_arch = "wasm32"))]
mod viewport_rasters;
pub mod raster_scale;
pub mod reaper;
pub mod render_graph;
pub mod block_search;
pub mod clip_boundary;
pub mod section_cull;
pub mod sub_select;
pub mod civil_follow;
pub mod follow_line;
pub mod composite_surface;
pub mod surface_explorer;
pub mod surface_intersect;
pub mod grading;
pub mod surface_tie;
pub mod text;
pub mod true_curves;
pub mod view;
mod view_history;
pub mod view_marks;

// Topic submodules split out of this root (each contributes `impl Scene`
// blocks and/or free functions). Pure text-move from the original mod.rs.
#[cfg(test)]
mod annotation_visibility_tests;
#[cfg(test)]
mod deferred_meshes_tests;
#[cfg(test)]
mod annotative_memo_tests;
#[cfg(test)]
mod dimension_text_grip_tests;
#[cfg(test)]
mod ucsicon_roundtrip_tests;
#[cfg(test)]
mod attribute_over_wipeout_tests;
#[cfg(test)]
mod sheet_frozen_layer_tests;
#[cfg(test)]
mod block_solid_fill_tests;
mod boundary;
mod boundary_gaps;
mod camera_ops;
#[cfg(test)]
mod draw_guard_key_tests;
#[cfg(test)]
mod face3d_highlight_index_tests;
#[cfg(test)]
mod hidden_line_face_color_tests;
#[cfg(test)]
mod dwg_edit_after_open_tests;
#[cfg(test)]
mod inline_bylayer_text_tests;
#[cfg(test)]
mod screen_palette_tests;
mod layer_restore;
#[cfg(test)]
mod layer_visibility_block_cache_tests;
#[cfg(test)]
mod layer_visibility_block_editor_tests;
#[cfg(test)]
mod layout_plot_settings_cache_tests;
#[cfg(test)]
mod ole_frame_plot_tests;
#[cfg(test)]
mod ole_resolution_tests;
mod open_space;
#[cfg(test)]
mod reference_only_tests;
#[cfg(test)]
mod point_table_tests;
#[cfg(test)]
mod resident_patch_adds_tests;
#[cfg(test)]
mod resident_patch_shorter_runs_tests;
#[cfg(test)]
mod solid_box_select_tests;
#[cfg(test)]
mod hidden_plot_outline_tests;
#[cfg(test)]
mod hidden_plot_tests;
#[cfg(test)]
mod solid_highlight_outline_tests;
#[cfg(test)]
mod sub_part_tests;
#[cfg(test)]
mod solid_outline_detail_tests;
pub use camera_ops::{add_background, copy_background, erase_background};
pub use raster_reseed::{ReseedDone, ReseedJob};
pub mod center_native;
pub mod centerline;
mod center_marks;
pub use crate::entities::centermark;
pub mod clipboard;
pub mod dimension_assoc;
pub mod dimension_assoc_chain;
pub use crate::entities::drawing_vars;
pub mod explode;
pub mod mline_style;
pub use dimension_assoc::{ReferenceStatus, ResolvedReference};
pub use page_setup::{apply_default_page_setup, document_page_setups, rotated_margins};
mod dwg_native_constraints;
mod entity;
pub use camera_ops::named_view_center;
pub use camera_ops::FindZoom;
pub use crate::display::hatch_model::gradient_tint_color;
pub use entity::normalize_block_terminators;
pub use entity::wire_thumbnail_bgra;
pub use entity::CreateBlockOptions;
mod group_layer;
mod named_selections;
mod reveal;
pub mod slot_table;
pub mod point_table;
pub use named_selections::{NamedSelectionRecall, NamedSelectionVisibility};
/// The one grip a whole picked group shows (GROUPDISPLAYMODE 1 and 2), at
/// the centre of its extents: each member carries it, so dragging it moves
/// the whole group.
pub const GROUP_GRIP_ID: usize = usize::MAX - 3;
#[cfg(test)]
mod hatch_boundary;
pub mod layout;
#[cfg(test)]
mod layout_viewport_tests;
mod limits;
pub mod modify;
#[cfg(test)]
mod selection_preview_tests;
#[cfg(test)]
mod sheet_underlay_tests;
#[cfg(test)]
mod sheet_paper_change_tests;
pub mod table_content;
pub use ocs_session::table_fields;
pub use modify::inverse_affine;
pub use modify::remap_copied_reactors;
pub use modify::remap_copied_viewport_clips;
mod mspace;
pub use mspace::ViewportScreenRegion;
pub mod named_parameters;
mod outline_detail;
mod page_setup;
mod paper;
pub mod plan_sheets;
pub mod preview;
mod project;
pub mod reference_only;
pub mod scene_markers;
mod selection;
mod viewport_areas;
mod viewport_color;
pub use selection::TableCellSelection;
pub use selection::SELECT_SIMILAR_DEFAULT;
pub use viewport_areas::ViewportArea;
#[cfg(test)]
mod base_walk_tests;
#[cfg(test)]
mod hidden_cloud_tests;
#[cfg(test)]
mod shared_overlay_tests;
#[cfg(test)]
mod plot_style_base_tests;
#[cfg(test)]
mod frozen_view_text_tests;
#[cfg(test)]
mod frozen_fill_tests;
#[cfg(test)]
mod viewport_fill_shape_tests;
#[cfg(test)]
mod clip_gradient_tests;
#[cfg(test)]
mod model_view_plot_tests;
#[cfg(test)]
mod viewport_fill_colour_tests;
#[cfg(test)]
mod viewport_solid_plot_tests;
#[cfg(test)]
mod locked_fill_fade_tests;
#[cfg(test)]
mod locked_text_fade_tests;
#[cfg(test)]
mod plot_style_fade_tests;
#[cfg(test)]
mod locked_nested_fade_tests;
#[cfg(test)]
mod frozen_view_placements_tests;
#[cfg(test)]
mod last_used_sheet_tests;
#[cfg(test)]
mod layout_switch_reuse_tests;
#[cfg(test)]
mod block_walk_tests;
#[cfg(test)]
mod layout_frame_wires_tests;
#[cfg(test)]
mod layout_saved_without_sheet_tests;
#[cfg(test)]
mod paper_sheet_depth_tests;
#[cfg(test)]
mod view_nobody_looked_through_tests;
#[cfg(test)]
mod hatch_elevation_depth_tests;
#[cfg(test)]
mod viewport_areas_tests;
#[cfg(test)]
mod viewport_depth_tests;
pub mod viewport_dimension_pick;
#[cfg(test)]
mod viewport_freeze_block_member_tests;
#[cfg(test)]
mod off_layer_reference_tests;
pub mod viewport_ref;
pub mod viewport_walk;
mod wide_lines;
#[cfg(test)]
mod viewport_underlay_tests;
pub use selection::pe_url_of;
pub mod parametric_constraints;
pub use crate::entities::xref_info;
pub mod parametric_solve;

#[cfg(any(test, feature = "test-hooks"))]
pub use boundary::SOURCES_EXAMINED;
pub use boundary::{
    boundary_entities, boundary_entities_from_sources, boundary_faces, boundary_faces_around,
    boundary_polyline_entities, entity_boundary_source_on_plane, exact_hatch_paths,
    hatch_boundary_rings, hatch_path_ring, live_segments_for_curves, remap_hatch_associations,
    ring_source_handles, rings_source_handles, selected_faces, separated_hatch_path_groups,
    sources_near_rings, BoundarySource,
};
pub use boundary::{drawn_hatch_path, new_hatch_paths, HatchLoopSource};
pub use boundary_gaps::{boundary_gaps_among, boundary_gaps_around};

// Parallel tessellation free functions live in `convert::tess` (alongside the
// other tessellation code); re-exported here so this root and sibling topic
// modules (each does `use super::*`) keep referencing them unqualified.
pub use convert::tess::{
    entity_world_aabb_f64, is_unindexable_entity, tessellate_entity_dim_text,
};

/// Solids and surfaces may also contain block references in visible history.
fn entity_uses_block_cache(entity: &EntityType) -> bool {
    matches!(
        entity,
        EntityType::Insert(_)
            | EntityType::Dimension(_)
            | EntityType::MultiLeader(_)
            | EntityType::Table(_)
            | EntityType::Solid3D(_)
            | EntityType::Surface(_)
    )
}

/// Keep construction-history curves in the same per-entity tessellation memo
/// as their parent, so navigation never rebuilds them on every frame.
///
/// `reference_only` is the scene's designation set: its membership decides
/// whether the produced wires carry the `WireModel::reference_only` click-
/// through stamp (see `scene::reference_only`).
#[allow(clippy::too_many_arguments)]
pub fn tessellate_entity(
    document: &Document,
    selected: &HashSet<Handle>,
    active_viewport: Option<Handle>,
    bg_color: [f32; 4],
    anno_scale: f32,
    annotation_scale_handle: Option<Handle>,
    entity: &EntityType,
    block_cache: Option<&cache::block_cache::BlockCache>,
    view_aabb: Option<[f32; 4]>,
    world_per_pixel: Option<f32>,
    viewport_lt: Option<f32>,
    reference_only: &HashSet<Handle>,
    display_options: cache::block_cache::DisplayOptions,
) -> Vec<WireModel> {
    tessellate_entity_in(
        document,
        selected,
        active_viewport,
        bg_color,
        anno_scale,
        annotation_scale_handle,
        entity,
        block_cache,
        view_aabb,
        world_per_pixel,
        viewport_lt.map(viewport_walk::ViewportLt::plain).as_ref(),
        ocs_session::EntityMarks { reference_only, attached: None, text_halos: None },
        display_options,
    )
}

/// [`tessellate_entity`] for content shown in a paper viewport, with how its
/// complex linetypes are walked there.
#[allow(clippy::too_many_arguments)]
pub fn tessellate_entity_in(
    document: &Document,
    selected: &HashSet<Handle>,
    active_viewport: Option<Handle>,
    bg_color: [f32; 4],
    anno_scale: f32,
    annotation_scale_handle: Option<Handle>,
    entity: &EntityType,
    block_cache: Option<&cache::block_cache::BlockCache>,
    view_aabb: Option<[f32; 4]>,
    world_per_pixel: Option<f32>,
    viewport_lt: Option<&viewport_walk::ViewportLt>,
    marks: ocs_session::EntityMarks<'_>,
    display_options: cache::block_cache::DisplayOptions,
) -> Vec<WireModel> {
    // A plugin's parts can stand in for the object's own lines: only those are
    // drawn, plotted, highlighted and picked then.
    let replaced = marks
        .attached
        .is_some_and(|store| store.replaced_by(entity.common().handle).is_some());
    let mut wires = if replaced {
        Vec::new()
    } else {
        convert::tess::tessellate_entity(
            document,
            selected,
            active_viewport,
            bg_color,
            anno_scale,
            annotation_scale_handle,
            entity,
            block_cache,
            view_aabb,
            world_per_pixel,
            viewport_lt,
            marks.reference_only,
            display_options,
        )
    };
    if matches!(entity, EntityType::Solid3D(_) | EntityType::Surface(_)) {
        let handle = entity.common().handle;
        for source in model::solid_history::loft_visible_history_entities(document, handle) {
            // Call the raw converter, not this wrapper: sources must not expand
            // the parent's history again through their shared selection handle.
            let mut construction = if let EntityType::Region(region) = &source {
                // Regions normally render through the mesh layer, so the raw
                // wire converter emits nothing. Decode every exact boundary,
                // including holes, then sample only for this cached display.
                let mut boundaries = Vec::new();
                if let Ok(ocs_solid::LoftSection::Profile { plane, wires, .. }) =
                    ocs_solid::loft_section_geometry(&[document::entities::EmbeddedEntity::Region(
                        region.as_ref().clone(),
                    )])
                {
                    let (color, _, _, line_weight_px, _) =
                        view::render::render_style_for_viewport(document, &source, active_viewport);
                    for boundary in wires {
                        for curve in boundary {
                            let points = curve
                                .tessellate(64.0 / std::f64::consts::TAU)
                                .into_iter()
                                .map(|point| plane.point_at(point));
                            let (points, points_low) = convert::tessellate::points_to_ds(points);
                            let mut wire = WireModel::solid(
                                handle.value().to_string(),
                                points,
                                color,
                                selected.contains(&handle),
                            );
                            wire.points_low = points_low.into();
                            wire.line_weight_px = line_weight_px;
                            boundaries.push(wire);
                        }
                    }
                }
                boundaries
            } else {
                convert::tess::tessellate_entity(
                    document,
                    selected,
                    active_viewport,
                    bg_color,
                    anno_scale,
                    annotation_scale_handle,
                    &source,
                    block_cache,
                    view_aabb,
                    world_per_pixel,
                    viewport_lt,
                    marks.reference_only,
                    Default::default(),
                )
            };
            for wire in &mut construction {
                wire.name = crate::display::wire_model::WireName::from_handle(handle);
                if !wire.selected {
                    wire.color = [1.0, 0.25, 0.25, wire.color[3]];
                }
                if !wire.fill_tris.is_empty() || !wire.fill_tris_low.is_empty() {
                    wire.fill_tris.clear();
                    wire.fill_tris_low.clear();
                }
            }
            wires.extend(construction);
        }
        for points in model::solid_history::composite_history_edges(document, handle) {
            let selected = selected.contains(&handle);
            let color = [1.0, 0.25, 0.25, 1.0];
            wires.push(WireModel::solid_f64(
                handle.value().to_string(),
                points,
                color,
                selected,
            ));
        }
    }
    // What plugins show with the object draws, plots and is picked as part of
    // it: each part takes the object's handle, layer and properties.
    if let Some(attached) = marks.attached.filter(|store| store.has(entity.common().handle)) {
        // The scale of the view, by its record as for annotative objects: a
        // pick or highlight in a viewport is not told the factor. A sheet's own
        // objects are in paper units already.
        let in_model = entity.common().owner_handle == document.header.model_space_block_handle;
        let attached_scale = match annotation_scale_handle
            .filter(|_| in_model)
            .and_then(|handle| document.objects.get(&handle))
        {
            Some(ObjectType::Scale(scale)) => scale.inverse_factor(),
            _ => f64::from(anno_scale),
        };
        for part in attached.entities(entity.common(), attached_scale) {
            // A mask has no frame; the fill comes with the other masks
            // (`Scene::attached_masks`).
            if matches!(part, EntityType::Wipeout(_)) {
                continue;
            }
            wires.extend(convert::tess::tessellate_entity(
                document,
                selected,
                active_viewport,
                bg_color,
                anno_scale,
                annotation_scale_handle,
                &part,
                None,
                view_aabb,
                world_per_pixel,
                viewport_lt,
                marks.reference_only,
                display_options,
            ));
        }
    }
    // The text of a block knows it already (`BlockCache::text_halos`).
    if let Some(layers) = marks.text_halos {
        let own = layers.has(&entity.common().layer);
        for wire in wires.iter_mut().filter(|wire| !wire.text_verts.is_empty()) {
            let halo = wire.effective_layer_str().map_or(own, |layer| layers.has(layer));
            wire.set_text_halo(halo);
        }
    }
    wires
}

/// The box the spatial index holds an object by: its own, grown over what
/// plugins show with it, or theirs alone when it stands in for the object.
fn indexed_aabb(
    document: &Document,
    attached: &ocs_session::attached_graphics::AttachedStore,
    scale: f64,
    entity: &EntityType,
) -> Option<[f64; 4]> {
    let own = entity_world_aabb_f64(entity)?;
    let handle = entity.common().handle;
    if !attached.has(handle) {
        return Some(own);
    }
    // Lines that are not drawn are not found either.
    let own = if attached.replaced_by(handle).is_some() {
        [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY]
    } else {
        own
    };
    attached.entities(entity.common(), scale).iter().try_fold(own, |all, part| {
        let (min, max) = crate::entities::bounds::entity_bounds_in(document, part);
        let grown =
            [all[0].min(min[0]), all[1].min(min[1]), all[2].max(max[0]), all[3].max(max[1])];
        grown.iter().all(|v| v.is_finite()).then_some(grown)
    })
}

/// The xdata application a paper layout's "show every annotative object" lives
/// under.
const LAYOUT_ANNOTATION_VISIBILITY_APP: &str = "AcadAnnoAV";

impl Scene {
    /// True for the modeler solid families whose wire path is an empty shell
    /// (their geometry lives in the mesh pipeline): B-rep corners for those
    /// come from the mesh edge list instead of wire points.
    fn is_solid_shell_entity(entity: &EntityType) -> bool {
        matches!(
            entity,
            EntityType::Solid3D(_)
                | EntityType::Region(_)
                | EntityType::Body(_)
                | EntityType::Surface(_)
        )
    }

    /// B-rep snap points for a solid ([`crate::scene::model::solid_model::brep_snaps`]): its
    /// vertices, edge middles, circular edges' centres and quadrants and planar face centres.
    /// Read from what its mesh kept, else from its cached kernel body, else from its ACIS data.
    /// A mesh from no B-rep offers the corners where its drawn edges meet or end; the joints of
    /// a curve's chords are no corners. Empty for non-solids.
    pub fn solid_snap_points(
        &self,
        handle: Handle,
    ) -> Vec<(glam::DVec3, crate::scene::model::wire_model::SnapHint)> {
        use crate::scene::convert::solid3d_tess::{region_record, solid_record};
        use crate::scene::model::solid_model::brep_snaps_of;
        use crate::scene::model::wire_model::SnapHint;
        let Some(entity) = self.session.document.get_entity(handle) else {
            return Vec::new();
        };
        if !Self::is_solid_shell_entity(entity) {
            return Vec::new();
        }
        let set = self
            .models.meshes
            .get(&handle)
            .or_else(|| self.models.block_meshes.get(&handle));
        let points = |snaps: &crate::scene::model::mesh_model::BrepSnaps| {
            snaps.points.iter().map(|(p, hint)| (glam::DVec3::from_array(*p), *hint)).collect()
        };
        if let Some(snaps) = set.and_then(|set| set.brep_snaps.as_deref()) {
            return points(snaps);
        }
        if let Some(body) = self.models.solid_models.get(&handle) {
            return points(&brep_snaps_of(body));
        }
        if let Some(set) = set {
            let (edges, lows) = set.geometry_edges();
            let mut degree: HashMap<[u64; 3], (glam::DVec3, usize)> = HashMap::default();
            for (a, b) in crate::scene::model::mesh_model::solid_edge_segments(edges, lows) {
                for p in [a, b] {
                    degree.entry([p.x.to_bits(), p.y.to_bits(), p.z.to_bits()]).or_insert((p, 0)).1 += 1;
                }
            }
            return degree
                .into_values()
                .filter(|(_, count)| *count != 2)
                .map(|(p, _)| (p, SnapHint::Vertex))
                .collect();
        }
        match entity {
            EntityType::Solid3D(s) => solid_record(s),
            EntityType::Region(r) => region_record(r),
            _ => None,
        }
        .map(|body| points(&brep_snaps_of(&body)))
        .unwrap_or_default()
    }

    /// Attach solid B-rep snaps to the entity's shell wire (the empty wire
    /// carrying only the insertion snap). History/construction wires keep
    /// their own points and are left alone; non-solids are untouched.
    /// Idempotent: a wire already carrying 3D snaps is skipped, so shared
    /// memo entries can pass through every assembly path safely.
    ///
    /// A solid the open left to the background job gets them when its mesh
    /// comes in and it is drawn again: read here, its body would be lifted
    /// and meshed now, one after another, for the points alone.
    pub fn attach_solid_snaps(&self, handle: Handle, wires: &mut [WireModel]) {
        use crate::scene::model::wire_model::SnapHint;
        if self.models.pending_meshes.contains(&handle) {
            return;
        }
        let points = self.solid_snap_points(handle);
        if points.is_empty() {
            return;
        }
        for wire in wires.iter_mut() {
            if !wire.points.is_empty() {
                continue;
            }
            if wire.snap_pts.iter().any(|(_, hint)| {
                matches!(
                    hint,
                    SnapHint::Vertex
                        | SnapHint::EdgeMidpoint
                        | SnapHint::FaceCenter
                        | SnapHint::Knot
                )
            }) {
                continue;
            }
            wire.snap_pts.extend(points.iter().copied());
        }
    }

    /// Live solid-face snaps for a command point: Nearest-to-face (screen
    /// nearest point on a mesh triangle) and Perpendicular-to-face (foot from
    /// `base` onto a triangle). Mesh triangles carry no B-rep face grouping,
    /// so faces are individual triangles here — the pre-baked `FaceCenter`
    /// hints (true B-rep faces) are the separate discrete counterpart.
    ///
    /// Solids inside blocks answer through the Model view's placements of
    /// them; xclipped views are not honored (the wire channel the pre-baked
    /// 3D hints ride is clipped; this direct mesh read is not).
    /// Worst case in those views is a snap with no geometry behind it —
    /// never a corrupt point.
    pub fn solid_face_snaps(
        &self,
        cursor_screen: iced::Point,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        aperture_px: f32,
        base: Option<glam::DVec3>,
        want_perp: bool,
        want_nearest: bool,
    ) -> Option<crate::snap::SnapResult> {
        self.solid_face_snaps_with_clip(
            cursor_screen,
            view_rot,
            eye,
            bounds,
            aperture_px,
            base,
            want_perp,
            want_nearest,
            None,
        )
    }

    pub fn solid_face_snaps_with_clip(
        &self,
        cursor_screen: iced::Point,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        aperture_px: f32,
        base: Option<glam::DVec3>,
        want_perp: bool,
        want_nearest: bool,
        clip: Option<&crate::snap::ViewportSnapClip>,
    ) -> Option<crate::snap::SnapResult> {
        let modes = crate::snap::SolidMeshSnapModes {
            face_perpendicular: want_perp,
            face_nearest: want_nearest,
            ..Default::default()
        };
        self.solid_mesh_snaps(cursor_screen, view_rot, eye, bounds, aperture_px, base, modes, clip)
    }

    /// Live snaps on solid meshes for a command point: the face modes as
    /// [`Self::solid_face_snaps`] gives them, and on the edges a B-rep solid
    /// draws the 2D Nearest and Perpendicular, and the Centre of a circular
    /// edge with the cursor on its rim. Solids placed by block references
    /// answer where the reference puts them (the Model view's placements).
    pub fn solid_mesh_snaps(
        &self,
        cursor_screen: iced::Point,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        aperture_px: f32,
        base: Option<glam::DVec3>,
        modes: crate::snap::SolidMeshSnapModes,
        clip: Option<&crate::snap::ViewportSnapClip>,
    ) -> Option<crate::snap::SnapResult> {
        use crate::snap::{
            closest_point_on_tri_2d, foot_on_triangle, snap_better, snap_priority, snap_tier,
            SnapType,
        };
        if !modes.any() || (self.models.meshes.is_empty() && self.models.block_meshes.is_empty()) {
            return None;
        }
        if !(aperture_px.is_finite() && aperture_px > 0.0) {
            return None;
        }
        let want_nearest = modes.face_nearest;
        let perp_base = modes.face_perpendicular.then_some(base).flatten();
        let edge_base = modes.edge_perpendicular.then_some(base).flatten();
        // Eye-plane guard: a triangle behind the perspective eye mirrors onto
        // visible pixels and would otherwise win a snap for a hidden face (#64).
        let project = |world: glam::DVec3| -> Option<[f32; 2]> {
            let ndc = crate::scene::view::projection::project_ndc(view_rot, eye, world)?;
            Some([
                (ndc.x + 1.0) * 0.5 * bounds.width,
                (1.0 - ndc.y) * 0.5 * bounds.height,
            ])
        };
        let in_bounds = |s: [f32; 2]| {
            s[0] >= 0.0 && s[0] <= bounds.width && s[1] >= 0.0 && s[1] <= bounds.height
        };
        let radius2 = aperture_px * aperture_px;
        let cursor = [cursor_screen.x, cursor_screen.y];
        // (tier, d2, sub, eye-depth², handle, hit): engine ordering, then
        // nearer-to-eye (coincident faces share pixels — the top face must
        // beat the bottom one), then the handle as a final deterministic
        // tie-break (mesh iteration order is not stable).
        let mut best: Option<(u8, f32, u8, f64, u64, crate::snap::SnapResult)> = None;
        let mut consider = |snap_type: SnapType,
                            world: glam::DVec3,
                            screen: [f32; 2],
                            d2: f32,
                            handle: Handle| {
            if !(d2 < radius2)
                || !in_bounds(screen)
                || clip.is_some_and(|clip| {
                    !clip.contains_screen_point(iced::Point::new(screen[0], screen[1]), bounds)
                })
            {
                return;
            }
            let (tier, sub) = (snap_tier(snap_type), snap_priority(snap_type));
            let depth2 = (world - eye).length_squared();
            let better = match &best {
                None => true,
                Some((bt, bd2, bs, bdepth2, bh, _)) => {
                    snap_better(tier, d2, sub, (*bt, *bd2, *bs))
                        || (tier == *bt
                            && (d2 - *bd2).abs() <= 1e-4
                            && sub == *bs
                            && (depth2 < *bdepth2 || (depth2 == *bdepth2 && handle.value() < *bh)))
                }
            };
            if better {
                best = Some((
                    tier,
                    d2,
                    sub,
                    depth2,
                    handle.value(),
                    crate::snap::SnapResult {
                        world,
                        screen: iced::Point::new(screen[0], screen[1]),
                        snap_type,
                        tangent_obj: None,
                        deferred: None,
                        extension_base: None,
                        extension_base2: None,
                        extension_origin: None,
                        extension_dir: None,
                        viewport: None,
                        source: Some(crate::snap::DimensionAssociationSource::inferred(handle)),
                        secondary_source: None,
                        model_point: None,
                    },
                ));
            }
        };
        let aperture_rect = [
            cursor[0] - aperture_px,
            cursor[1] - aperture_px,
            cursor[0] + aperture_px,
            cursor[1] + aperture_px,
        ];
        let frustum = crate::scene::pick::interaction_index::ScreenRectFrustum::new(
            aperture_rect,
            view_rot,
            eye,
            bounds,
        );
        // Solids inside blocks draw as one placement per reference; the Model
        // view's mesh list holds them, in model space.
        let placed = (self.content_render_block_handle() == self.model_space_block_handle())
            .then(|| self.meshes_arc());
        let sets = self.models.meshes.iter().map(|(handle, set)| (*handle, set)).chain(
            placed
                .iter()
                .flat_map(|all| all.iter())
                .filter(|set| set.instance_transform.is_some())
                .filter_map(|set| Some((set.instance_handle.or(set.entity_handle())?, set.as_ref()))),
        );
        for (handle, set) in sets {
            let xform = set.instance_transform.as_ref();
            let to_world = |p: glam::DVec3| match xform {
                Some(xform) => {
                    let v = xform.apply(document::types::Vector3::new(p.x, p.y, p.z));
                    glam::DVec3::new(v.x, v.y, v.z)
                }
                None => p,
            };
            // A box of the set's own space as one of model space.
            let world_box = |lo: [f64; 3], hi: [f64; 3]| {
                if xform.is_none() {
                    return (lo, hi);
                }
                let mut out = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
                for corner in 0..8 {
                    let pick = |k: usize| if corner >> k & 1 == 0 { lo[k] } else { hi[k] };
                    let p = to_world(glam::DVec3::new(pick(0), pick(1), pick(2)));
                    for (k, value) in p.to_array().into_iter().enumerate() {
                        out.0[k] = out.0[k].min(value);
                        out.1[k] = out.1[k].max(value);
                    }
                }
                out
            };
            if !frustum.aabb_intersects(
                [
                    set.world_aabb[0] as f64,
                    set.world_aabb[1] as f64,
                    set.z_aabb[0] as f64,
                ],
                [
                    set.world_aabb[2] as f64,
                    set.world_aabb[3] as f64,
                    set.z_aabb[1] as f64,
                ],
            ) {
                continue;
            }
            if let Some(snaps) = set.brep_snaps.as_deref().filter(|_| {
                modes.edge_nearest || modes.edge_perpendicular || modes.edge_centre
            }) {
                let (edges, lows) = set.geometry_edges();
                let point = |i: usize| {
                    let high = edges[i];
                    let low = lows.get(i).copied().unwrap_or([0.0; 3]);
                    to_world(glam::DVec3::new(
                        high[0] as f64 + low[0] as f64,
                        high[1] as f64 + low[1] as f64,
                        high[2] as f64 + low[2] as f64,
                    ))
                };
                // Centre, unit normal and radius in model space.
                let circles: Vec<(glam::DVec3, glam::DVec3, f64)> = if modes.edge_centre {
                    snaps
                        .circles
                        .iter()
                        .filter_map(|(c, n, r)| {
                            let (c, n) = (glam::DVec3::from_array(*c), glam::DVec3::from_array(*n));
                            let centre = to_world(c);
                            let normal = (to_world(c + n) - centre).normalize_or_zero();
                            let rim = to_world(c + n.any_orthonormal_vector() * *r);
                            (normal != glam::DVec3::ZERO).then(|| (centre, normal, rim.distance(centre)))
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                // Only the drawn edges: the isolines that follow them are no edges.
                for i in 0..snaps.edge_verts.min(edges.len()) / 2 {
                    let (a, b) = (point(2 * i), point(2 * i + 1));
                    if !(a.is_finite() && b.is_finite()) {
                        continue;
                    }
                    let (Some(sa), Some(sb)) = (project(a), project(b)) else {
                        continue;
                    };
                    if cursor[0] < sa[0].min(sb[0]) - aperture_px
                        || cursor[0] > sa[0].max(sb[0]) + aperture_px
                        || cursor[1] < sa[1].min(sb[1]) - aperture_px
                        || cursor[1] > sa[1].max(sb[1]) + aperture_px
                    {
                        continue;
                    }
                    let (dx, dy) = (sb[0] - sa[0], sb[1] - sa[1]);
                    let length2 = dx * dx + dy * dy;
                    let t = if length2 > 0.0 {
                        (((cursor[0] - sa[0]) * dx + (cursor[1] - sa[1]) * dy) / length2).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let q = [sa[0] + dx * t, sa[1] + dy * t];
                    let d2 = (q[0] - cursor[0]).powi(2) + (q[1] - cursor[1]).powi(2);
                    if modes.edge_nearest {
                        consider(SnapType::Nearest, a.lerp(b, t as f64), q, d2, handle);
                    }
                    if d2 < radius2 {
                        for (centre, normal, radius) in &circles {
                            let tolerance = 1e-3 * radius;
                            let on = |p: glam::DVec3| {
                                (p.distance(*centre) - radius).abs() <= tolerance
                                    && (p - *centre).dot(*normal).abs() <= tolerance
                            };
                            if on(a) && on(b) {
                                if let Some(screen) = project(*centre) {
                                    consider(SnapType::Center, *centre, screen, d2, handle);
                                }
                            }
                        }
                    }
                    if let Some(base3d) = edge_base {
                        let ab = b - a;
                        let along = (base3d - a).dot(ab) / ab.length_squared();
                        if (0.0..=1.0).contains(&along) {
                            let foot = a + ab * along;
                            if let Some(sf) = project(foot) {
                                let d2 = (sf[0] - cursor[0]).powi(2) + (sf[1] - cursor[1]).powi(2);
                                consider(SnapType::Perpendicular, foot, sf, d2, handle);
                            }
                        }
                    }
                }
            }
            if !(want_nearest || perp_base.is_some()) {
                continue;
            }
            let Some(lod) = set.geometry_lods().first() else {
                continue;
            };
            if lod.indices.len() < 3 {
                continue;
            }
            let mut evaluate_triangle = |tri: &[u32]| {
                let mut v = [glam::DVec3::ZERO; 3];
                let mut ok = true;
                for (slot, index) in v.iter_mut().zip(tri.iter()) {
                    let (Some(high), low) = (
                        lod.verts.get(*index as usize),
                        lod.verts_low
                            .get(*index as usize)
                            .copied()
                            .unwrap_or([0.0; 3]),
                    ) else {
                        ok = false;
                        break;
                    };
                    *slot = to_world(glam::DVec3::new(
                        high[0] as f64 + low[0] as f64,
                        high[1] as f64 + low[1] as f64,
                        high[2] as f64 + low[2] as f64,
                    ));
                    if !slot.is_finite() {
                        ok = false;
                        break;
                    }
                }
                if !ok {
                    return;
                }
                let [a, b, c] = v;
                let (Some(sa), Some(sb), Some(sc)) = (project(a), project(b), project(c)) else {
                    return;
                };
                // Per-triangle screen reject before any 3D work.
                let (tx0, ty0) = (sa[0].min(sb[0]).min(sc[0]), sa[1].min(sb[1]).min(sc[1]));
                let (tx1, ty1) = (sa[0].max(sb[0]).max(sc[0]), sa[1].max(sb[1]).max(sc[1]));
                if cursor[0] < tx0 - aperture_px
                    || cursor[0] > tx1 + aperture_px
                    || cursor[1] < ty0 - aperture_px
                    || cursor[1] > ty1 + aperture_px
                {
                    return;
                }
                if want_nearest {
                    let (q, d2, w) = closest_point_on_tri_2d(cursor, sa, sb, sc);
                    if d2 < radius2 {
                        let world = a * w[0] as f64 + b * w[1] as f64 + c * w[2] as f64;
                        consider(SnapType::NearestFace, world, q, d2, handle);
                    }
                }
                if let Some(base3d) = perp_base {
                    if let Some(foot) = foot_on_triangle(base3d, a, b, c) {
                        if let Some(sf) = project(foot) {
                            let dx = sf[0] - cursor[0];
                            let dy = sf[1] - cursor[1];
                            consider(
                                SnapType::FacePerpendicular,
                                foot,
                                sf,
                                dx * dx + dy * dy,
                                handle,
                            );
                        }
                    }
                }
            };
            if let Some(bvh) = set.geometry_triangle_bvh(0) {
                use parry3d_f64::partitioning::TraversalAction;

                bvh.traverse(|node| {
                    let mins = node.mins();
                    let maxs = node.maxs();
                    let (lo, hi) = world_box([mins.x, mins.y, mins.z], [maxs.x, maxs.y, maxs.z]);
                    if !frustum.aabb_intersects(lo, hi) {
                        return TraversalAction::Prune;
                    }
                    if let Some(tri_idx) = node.leaf_data() {
                        let start = (tri_idx as usize) * 3;
                        if let Some(tri) = lod.indices.get(start..start + 3) {
                            evaluate_triangle(tri);
                        }
                    }
                    TraversalAction::Continue
                });
            } else {
                for tri in lod.indices.chunks_exact(3) {
                    evaluate_triangle(tri);
                }
            }
        }
        best.map(|(_, _, _, _, _, hit)| hit)
    }
}

/// Result of `Scene::entity_index()`. The wire path queries `tree` for
/// view-rect candidates and also always emits `unbounded_handles`
/// (entities with no usable bbox — legacy `UNBOUNDED_AABB` sentinel).
#[derive(Clone)]
pub struct EntityIndex {
    pub tree: pick::quadtree::QuadTree,
    pub unbounded_handles: Vec<Handle>,
    // Association points can extend beyond the drawn entity (e.g. a
    // trimmed ellipse's axes). Never enlarge the boxes used for culling.
    dimension_extras: Vec<Handle>,
}

impl Scene {
    /// The viewport whose layer overrides style a model-space build. `None`
    /// when no layer overrides anything in it: such a viewport draws the
    /// model like any other, so it shares the tessellation memo with the
    /// model view and the other viewports at its scale instead of clearing
    /// it (#3723: every viewport of every layout re-tessellated the model).
    pub(crate) fn model_style_viewport(&self, style_viewport: Option<Handle>) -> Option<Handle> {
        use document::objects::KnownXRecordKind as Kind;
        let doc = &self.session.document;
        style_viewport.or(self.session.active_viewport).filter(|viewport| {
            doc.layers.iter().any(|layer| {
                [
                    Kind::LayerViewportColorOverride,
                    Kind::LayerViewportLinetypeOverride,
                    Kind::LayerViewportLineweightOverride,
                    Kind::LayerViewportAlphaOverride,
                ]
                .into_iter()
                .any(|kind| doc.layer_viewport_overrides(layer.handle, kind).iter().any(|(handle, _)| handle == viewport))
            })
        })
    }

    /// Layers `viewport` overrides any property of.
    pub(crate) fn viewport_restyled_layers(&self, viewport: Handle) -> Vec<Handle> {
        use document::objects::KnownXRecordKind as Kind;
        let doc = &self.session.document;
        doc.layers
            .iter()
            .filter(|layer| {
                [
                    Kind::LayerViewportColorOverride,
                    Kind::LayerViewportLinetypeOverride,
                    Kind::LayerViewportLineweightOverride,
                    Kind::LayerViewportAlphaOverride,
                ]
                .into_iter()
                .any(|kind| doc.layer_viewport_overrides(layer.handle, kind).iter().any(|(handle, _)| *handle == viewport))
            })
            .map(|layer| layer.handle)
            .collect()
    }
}

/// Hash of every baked display input a memoized tessellation depends on; a
/// memo entry is reusable only under the guard it was built with.
fn tess_memo_guard(
    view_aabb: Option<[f32; 4]>,
    anno: f32,
    annotation_scale_handle: Option<Handle>,
    all_visible: bool,
    bg: [f32; 4],
    avp: Option<Handle>,
) -> u64 {
    let mut g: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |x: u64| g = g.rotate_left(13) ^ x;
    // wpp removed from guard: GPU analytical rendering handles
    // circles/arcs/ellipses, Point ignores wpp, and Light (the
    // only remaining wpp consumer) is rare enough that its stale
    // glyphs don't justify clearing every memoized entity on zoom.
    if let Some(v) = view_aabb {
        for c in v {
            mix(c.to_bits() as u64);
        }
    }
    mix(anno.to_bits() as u64);
    mix(annotation_scale_handle
        .map(|handle| handle.value())
        .unwrap_or(0));
    mix(all_visible as u64);
    // Direct entities and inherited/faded block colours still bake
    // the background before Batches::finalize records its inputs.
    for channel in bg {
        mix(channel.to_bits() as u64);
    }
    mix(avp.map(|h| h.value()).unwrap_or(0));
    // The SDF atlas generation is not here: a growth or re-bake stales only
    // the memoized text (see `drop_stale_text`), not every entity.
    g
}

/// [`tess_memo_guard`] split by what each input reaches: `.0` the view box,
/// a viewport's style overrides and constraint shading (every entity), `.1`
/// the annotation scale and ANNOALLVISIBLE (annotation geometry only), `.2`
/// the background (block colours and lock fades, which bake it).
fn tess_memo_guard_parts(
    view_aabb: Option<[f32; 4]>,
    anno: f32,
    annotation_scale_handle: Option<Handle>,
    all_visible: bool,
    bg: [f32; 4],
    avp: Option<Handle>,
    constraint_shading: bool,
) -> (u64, u64, u64) {
    let hash = |values: &[u64]| {
        values
            .iter()
            .fold(0xcbf2_9ce4_8422_2325_u64, |g, &x| g.rotate_left(13) ^ x)
    };
    let mut hard: Vec<u64> = view_aabb
        .into_iter()
        .flatten()
        .map(|c| c.to_bits() as u64)
        .collect();
    hard.push(avp.map_or(0, |h| h.value()));
    hard.push(u64::from(constraint_shading));
    let anno = hash(&[
        anno.to_bits() as u64,
        annotation_scale_handle.map_or(0, |handle| handle.value()),
        u64::from(all_visible),
    ]);
    let bg = hash(&bg.map(|channel| channel.to_bits() as u64));
    (hash(&hard), anno, bg)
}

/// Whether a memoized entity's colours bake the background, past what
/// `resolve_colors_for_bg` redoes from each wire's raw colour: a fade toward
/// it on a locked layer, and anything drawn through the block cache, whose
/// raw colours already carry the inherited, faded result.
fn bakes_background(document: &Document, entity: &EntityType) -> bool {
    matches!(
        entity,
        EntityType::Insert(_)
            | EntityType::Dimension(_)
            | EntityType::MultiLeader(_)
            | EntityType::Table(_)
            | EntityType::Solid3D(_)
            | EntityType::Surface(_)
    ) || crate::scene::view::render::layer_locked(document, entity)
}

/// Whether a wire's colours were adapted to the background with nothing kept
/// to redo it: no recorded raw colour, and a colour (or glyph colour)
/// `adapt_to_bg` swaps — pure black or white.
fn wire_bakes_background(wire: &WireModel) -> bool {
    let adaptable = |color: &[f32; 4]| color[..3] == [1.0; 3] || color[..3] == [0.0; 3];
    wire.bg_adapt.is_none()
        && (adaptable(&wire.color) || wire.text_verts.iter().any(|vertex| adaptable(&vertex.color)))
}

/// SDF glyph quads bake the atlas UV of each tile, so an atlas growth or
/// re-bake (which rescale / rewind every UV) makes memoized text address the
/// wrong tile: garbage on screen, and a silent miss in the PDF export's glyph
/// lookup (#385 under #347's conditions). When the generation `cell` was
/// built under moved, the runs carrying glyphs are dropped; the rest stay,
/// so a first open's atlas growth no longer re-tessellates the whole
/// drawing (#2164).
fn drop_stale_text(
    scene: &Scene,
    memo: &mut slot_table::MemoRuns,
    cell: &std::cell::Cell<u64>,
) {
    let now = crate::scene::text::sdf_atlas::generation();
    if cell.get() != now {
        memo.retain(|_, run| {
            scene
                .resolve_memo_run(run)
                .is_some_and(|hit| !hit.wires().iter().any(WireModel::has_text_geometry))
        });
        cell.set(now);
    }
}

/// A complex linetype bakes the viewport's PSLTSCALE factor into its wires, so
/// a new factor stales the memoized runs the dependency index files under
/// annotation geometry (complex-linetype users among them), not every entity.
fn drop_stale_complex_lt(
    scene: &Scene,
    memo: &mut slot_table::MemoRuns,
    cell: &std::cell::Cell<u64>,
) {
    let now = scene.viewport_complex_lt_guard();
    if cell.get() == now {
        return;
    }
    cell.set(now);
    if memo.is_empty() {
        return;
    }
    if scene.caches.dependency_index_cache.borrow().is_none() {
        let index = scene.rebuild_dependency_index();
        *scene.caches.dependency_index_cache.borrow_mut() = Some(Arc::new(index));
    }
    let before = memo.len();
    for handle in scene.caches.dependency_dirty.borrow().iter() {
        memo.remove(handle);
    }
    if let Some(index) = scene.caches.dependency_index_cache.borrow().as_ref() {
        for handle in index.annotation_wires.renders() {
            memo.remove(&handle);
        }
    }
    crate::perf_record!("[perf] memo-complex-lt-drop dropped={} of {before}", before - memo.len());
}

/// The entities a style, layer or category reaches: the handles to redraw
/// (render) and the handles whose own definition changes (source).
///
/// An entity drawn by itself is both, which is nearly every entity of a large
/// drawing, so it is held once in `own` instead of in two sets: on 100k
/// POINT this halves the per-entity cost of the layer and point targets
/// (#4429). The three sets never share a handle.
#[derive(Clone, Default)]
#[cfg_attr(test, derive(PartialEq))]
struct DependencyTargets {
    own: slot_table::SlotSet<Handle>,
    render_only: slot_table::SlotSet<Handle>,
    source_only: slot_table::SlotSet<Handle>,
    /// Render handles reached through a block definition (INSERTs and other
    /// block users), as opposed to entities that carry the name themselves.
    block_users: HashSet<Handle>,
    touches_block_definition: bool,
}

impl DependencyTargets {
    /// `handle` renders itself: a render and a source handle at once.
    fn insert_own(&mut self, handle: Handle) {
        self.render_only.remove(&handle);
        self.source_only.remove(&handle);
        self.own.insert(handle);
    }

    fn insert_render(&mut self, handle: Handle) {
        if self.own.contains(&handle) {
            return;
        }
        if self.source_only.remove(&handle) {
            self.own.insert(handle);
        } else {
            self.render_only.insert(handle);
        }
    }

    fn insert_source(&mut self, handle: Handle) {
        if self.own.contains(&handle) {
            return;
        }
        if self.render_only.remove(&handle) {
            self.own.insert(handle);
        } else {
            self.source_only.insert(handle);
        }
    }

    fn extend_renders(&mut self, handles: impl IntoIterator<Item = Handle>) {
        for handle in handles {
            self.insert_render(handle);
        }
    }

    fn renders(&self) -> impl Iterator<Item = Handle> + '_ {
        self.own.iter().chain(self.render_only.iter())
    }

    fn sources(&self) -> impl Iterator<Item = Handle> + '_ {
        self.own.iter().chain(self.source_only.iter())
    }

    fn is_empty(&self) -> bool {
        !self.has_renders() && self.source_only.is_empty()
    }

    fn has_renders(&self) -> bool {
        !self.own.is_empty() || !self.render_only.is_empty()
    }

    fn render_count(&self) -> usize {
        self.own.len() + self.render_only.len()
    }

    fn renders_contain(&self, handle: &Handle) -> bool {
        self.own.contains(handle) || self.render_only.contains(handle)
    }

    #[cfg(test)]
    fn sources_contain(&self, handle: &Handle) -> bool {
        self.own.contains(handle) || self.source_only.contains(handle)
    }

    fn extend_from(&mut self, other: &DependencyTargets) {
        for handle in other.own.iter() {
            self.insert_own(handle);
        }
        for handle in other.render_only.iter() {
            self.insert_render(handle);
        }
        for handle in other.source_only.iter() {
            self.insert_source(handle);
        }
        self.block_users.extend(other.block_users.iter().copied());
        self.touches_block_definition |= other.touches_block_definition;
    }
}

#[derive(Clone, Copy)]
enum DependencyKind {
    Layer,
    Linetype,
    TextStyle,
    DimStyle,
}

impl DependencyKind {
    /// Whether `entity` can carry one of the `wanted` (normalized) names: never
    /// false for an object the dependency index lists under one. `known`
    /// remembers the answer per name, which repeat across a drawing.
    fn may_name<'a>(
        self,
        entity: &'a EntityType,
        wanted: &HashSet<String>,
        known: &mut HashMap<&'a str, bool>,
    ) -> bool {
        let mut is_wanted = |name: &'a str| {
            *known.entry(name).or_insert_with(|| wanted.contains(&normalize_name(name)))
        };
        let attributes = match entity {
            EntityType::Insert(insert) => insert.attributes.as_slice(),
            _ => &[],
        };
        match self {
            DependencyKind::Layer => {
                is_wanted(&entity.common().layer)
                    || attributes.iter().any(|attribute| is_wanted(&attribute.common.layer))
            }
            // The styles and cells of the last four name linetypes as well.
            DependencyKind::Linetype => {
                is_wanted(&entity.common().linetype)
                    || attributes.iter().any(|attribute| is_wanted(&attribute.common.linetype))
                    || matches!(
                        entity,
                        EntityType::Dimension(_)
                            | EntityType::MLine(_)
                            | EntityType::MultiLeader(_)
                            | EntityType::Table(_)
                    )
            }
            DependencyKind::TextStyle | DependencyKind::DimStyle => true,
        }
    }
}

/// The render roots an entity contributes to a dependency target. Kept as a
/// borrow rather than a collected set so the common direct-render case adds
/// its single handle without allocating.
#[derive(Clone, Copy)]
enum RenderHandles<'a> {
    SelfOnly(Handle),
    /// The entity lives inside a block definition; it renders through the
    /// outer references that draw that block. `None` when the definition has
    /// no root users yet.
    Block(Option<&'a HashSet<Handle>>),
    /// The entity lives in the block open in the block editor: the editor
    /// draws it by itself, and the references to that block draw it too.
    EditedBlock(Handle, Option<&'a HashSet<Handle>>),
}

impl RenderHandles<'_> {
    fn extend_into(&self, target: &mut DependencyTargets, source: Handle) {
        match self {
            RenderHandles::SelfOnly(handle) if *handle == source => target.insert_own(source),
            RenderHandles::SelfOnly(handle) => {
                target.insert_render(*handle);
                target.insert_source(source);
            }
            RenderHandles::Block(roots) => {
                target.insert_source(source);
                target.touches_block_definition = true;
                if let Some(roots) = roots {
                    target.extend_renders(roots.iter().copied());
                    target.block_users.extend(roots.iter().copied());
                }
            }
            RenderHandles::EditedBlock(handle, roots) => {
                RenderHandles::SelfOnly(*handle).extend_into(target, source);
                RenderHandles::Block(*roots).extend_into(target, source);
            }
        }
    }
}

/// A Civil 3D object: drawn from its record, its markers and labels are
/// sized by the current annotation scale, so a new scale redraws it.
fn civil_follows_annotation_scale(entity: &EntityType) -> bool {
    matches!(entity, EntityType::Extended(x)
        if matches!(&x.data, document::entities::ExtendedEntityData::Civil(data) if data.civil_kind().is_some()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AnnotationWires {
    None,
    WalksOnly,
    Whole,
}

#[derive(Default)]
#[cfg_attr(test, derive(PartialEq))]
struct SceneDependencyIndex {
    layers: HashMap<String, DependencyTargets>,
    linetypes: HashMap<String, DependencyTargets>,
    text_styles: HashMap<String, DependencyTargets>,
    dim_styles: HashMap<String, DependencyTargets>,
    object_styles: HashMap<Handle, DependencyTargets>,
    points: DependencyTargets,
    text_geometry: DependencyTargets,
    annotation_geometry: DependencyTargets,
    /// The part of `annotation_geometry` whose wires follow the scale: a
    /// hatch draws no wire (its fill has its own cache), so a new viewport
    /// scale re-tessellating every hatch and every reference holding one
    /// was most of a 1.5 s MVIEW on a hatch-heavy sheet.
    annotation_wires: DependencyTargets,
    /// The part of `annotation_wires` whose every wire follows the scale.
    /// Left out: a reference reached only through members whose complex
    /// linetype is walked at expand time. Those walks are wires of their own
    /// ([`WireStyle::follows_scale`]), and the rest of the reference holds
    /// still at every scale.
    ///
    /// [`WireStyle::follows_scale`]: crate::display::wire_model::WireStyle::follows_scale
    annotation_whole_wires: DependencyTargets,
    /// The part of `annotation_wires` a linetype scale can reach while the
    /// annotation scale stays: all but what annotative text and references
    /// alone bring in (#5862).
    linetype_wires: DependencyTargets,
    signatures: slot_table::SlotTable<Handle, u64>,
    /// Block name (normalised) → the layout entities that draw it, nested
    /// references included.
    block_roots: HashMap<String, HashSet<Handle>>,
    wipeout_hosts: HashSet<Handle>,
}

/// Whether `layer` is off, frozen or left out by the LAYWALK set `walk`.
fn layer_hidden_in(document: &Document, walk: Option<&HashSet<Handle>>, layer: &str) -> bool {
    document.layers.get(layer).is_some_and(|record| {
        record.flags.off
            || record.flags.frozen
            || walk.is_some_and(|walk| !walk.contains(&record.handle))
    })
}

fn hatch_interaction_aabb(hatch: &model::hatch_model::HatchModel) -> Option<[f64; 4]> {
    let mut aabb = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for [x, y] in hatch.boundary.iter().copied() {
        if !x.is_finite() || !y.is_finite() {
            continue;
        }
        let x = hatch.world_origin[0] + x as f64;
        let y = hatch.world_origin[1] + y as f64;
        aabb[0] = aabb[0].min(x);
        aabb[1] = aabb[1].min(y);
        aabb[2] = aabb[2].max(x);
        aabb[3] = aabb[3].max(y);
    }
    aabb.iter().all(|value| value.is_finite()).then_some(aabb)
}

/// Whether a wire's geometry meets a world-XY box `[min_x, min_y, max_x,
/// max_y]`. A wire with no finite stored box is measured from what it
/// carries (points, fills, snap features); one carrying nothing never meets.
fn wire_meets_xy_box(wire: &WireModel, query: [f64; 4]) -> bool {
    // The stored box is f32: allow its rounding at survey coordinates. Scaled
    // by the query, not the wire, so a construction line's huge far end does
    // not widen it.
    let pad = 1e-6 * query.iter().fold(1.0f64, |m, v| m.max(v.abs()));
    let meets = |[x0, y0, x1, y1]: [f64; 4]| {
        x1 + pad >= query[0] && x0 - pad <= query[2] && y1 + pad >= query[1] && y0 - pad <= query[3]
    };
    if wire.aabb.iter().all(|value| value.is_finite()) {
        return meets(wire.aabb.map(f64::from));
    }
    fn combine<'a>(
        high: &'a [[f32; 3]],
        low: model::point_residuals::ResidualView<'a>,
    ) -> impl Iterator<Item = [f64; 2]> + 'a {
        high.iter().enumerate().map(move |(index, point)| {
            let residual = low.get(index).unwrap_or([0.0; 3]);
            [
                point[0] as f64 + residual[0] as f64,
                point[1] as f64 + residual[1] as f64,
            ]
        })
    }
    let mut aabb = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for [x, y] in combine(&wire.points, wire.points_low.view())
        .chain(combine(
            &wire.fill_tris,
            model::point_residuals::ResidualView::Xyz(&wire.fill_tris_low),
        ))
        .chain(wire.key_vertices.iter().map(|point| [point[0], point[1]]))
        .chain(wire.iter_snap_points().map(|(point, _)| [point.x, point.y]))
    {
        if x.is_finite() && y.is_finite() {
            aabb = [
                aabb[0].min(x),
                aabb[1].min(y),
                aabb[2].max(x),
                aabb[3].max(y),
            ];
        }
    }
    aabb.iter().all(|value| value.is_finite()) && meets(aabb)
}

/// The style a viewport plots in: its shade plot (1 wireframe, 2 hidden,
/// 3 rendered), or the style it displays.
fn viewport_plot_mode(
    viewport: &document::entities::Viewport,
) -> document::entities::ViewportRenderMode {
    match viewport.shade_plot_mode {
        1 => document::entities::ViewportRenderMode::Wireframe2D,
        2 => document::entities::ViewportRenderMode::HiddenLine,
        3 => document::entities::ViewportRenderMode::GouraudShaded,
        _ => viewport.render_mode,
    }
}

fn mesh_list(models: Vec<MeshLodSet>) -> Arc<MeshList> {
    Arc::new(models.into_iter().map(Arc::new).collect())
}

fn mesh_interaction_aabb(set: &model::mesh_model::MeshLodSet) -> Option<[f64; 6]> {
    if let Some(aabb) = set.instance_aabb {
        return Some(aabb);
    }
    *set.cached_interaction_aabb.get_or_init(|| {
        let mut aabb = [
            f64::INFINITY,
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        let mut include = |high: [f32; 3], low: [f32; 3]| {
            let point = [
                high[0] as f64 + low[0] as f64,
                high[1] as f64 + low[1] as f64,
                high[2] as f64 + low[2] as f64,
            ];
            if point.iter().all(|value| value.is_finite()) {
                for axis in 0..3 {
                    aabb[axis] = aabb[axis].min(point[axis]);
                    aabb[axis + 3] = aabb[axis + 3].max(point[axis]);
                }
            }
        };
        for mesh in &set.lods {
            for (index, &high) in mesh.verts.iter().enumerate() {
                include(high, mesh.verts_low.get(index).copied().unwrap_or([0.0; 3]));
            }
        }
        for (index, &high) in set.edge_verts.iter().enumerate() {
            include(
                high,
                set.edge_verts_low.get(index).copied().unwrap_or([0.0; 3]),
            );
        }
        aabb.iter().all(|value| value.is_finite()).then_some(aabb)
    })
}

pub use entity::BlockObjectMode;
pub use model::hatch_model::HatchModel;
pub use preview::{AreaPreviewRegion, AreaPreviewSource};
pub use model::image_model::ImageModel;
pub use model::mesh_model::{MeshList, MeshLodSet};
pub use model::object::{GripApply, GripDef};
pub use model::wire_model::{WireGeom, WireModel};
use pick::interaction_index::{InteractionCandidates, InteractionIndex, SnapQueryCategory};
use pick::point_query::PointArea;
pub use parametric_solve::status::{display_color, normalize_color};
pub use pick::selection_state::SelectionState;
pub use project::{PlotImage, UnderlayPage};
pub use scale_list::ViewportLayers;
pub use page_setup::NO_DEVICE_STORED_NAME;
pub use pipeline::uniforms::Uniforms;
pub use pipeline::viewcube::{
    hit_test, hit_test_cardinal, hover_id, CubeRegion, NudgeDir, VIEWCUBE_DRAW_PX, VIEWCUBE_PAD,
    VIEWCUBE_PX, VIEWCUBE_REGION_PX, VIEWCUBE_RENDER_PX,
};
pub use view::camera::Camera;
pub use view::camera::Projection;
pub use view_spacing::ViewSpacing;

use crate::entities::transform::EntityTransform;
use document::entities::{Block, BlockEnd, Insert as DxfInsert};
use document::entities::{
    BoundaryEdge, BoundaryPath, Hatch as DxfHatch, PolylineEdge, Solid as DxfSolid,
};
use document::objects::ObjectType;
use document::tables::normalize_name;
use document::types::Vector2;
use document::{Document, EntityType, Handle, TableEntry};
use glam;
use iced::time::Duration;
use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
pub use crate::entities::insert::BlockScalePolicy;
pub use crate::entities::insert::INSERT_ATTRIBUTE_RANK;
pub use crate::entities::viewport::vp_effective_scale;

/// Global counter so every Scene and every geometry mutation gets a
/// process-wide unique epoch. This prevents two different tabs (Scenes)
/// from ever sharing the same epoch value, which would cause the shared
/// GPU Pipeline to skip re-uploading geometry when switching tabs.
static GEOMETRY_EPOCH: AtomicU64 = AtomicU64::new(1);

/// Process-wide monotonic id stamped each time the Model wire set is built.
/// The set is held static across camera moves, so the id stays the same every
/// frame until the geometry epoch changes — it uniquely identifies a wire
/// buffer's *content* across frames. The GPU pipeline gates wire re-upload on
/// it: an unchanged id means the world-space wire buffer is not re-sent.
/// Monotonic (never reused) → free of the ABA hazard a raw `Arc` pointer would
/// carry when an address is freed and reallocated.
static WIRE_CONTENT_GEN: AtomicU64 = AtomicU64::new(1);

/// How a single entity changed in a geometry bump. `Modified` covers both a
/// coordinate edit and a property (colour / layer / linetype) change — anything
/// that alters the entity's tessellated output. A property-only recolour that
/// could touch just the GPU WireConst slot is folded into `Modified` for now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChangeKind {
    Added,
    Removed,
    Modified,
    /// Only extended data that nothing in the program reads. Never enters the
    /// geometry journal; see [`Scene::note_record_changes`].
    Record,
}

/// One geometry mutation's delta record. `changes` names the exact handles that
/// changed; `full` marks a mutation that can't enumerate its handles (undo/redo,
/// file open, style/display change, any bulk op) and forces every consumer that
/// spans it to fall back to a whole-drawing rebuild. Every `geometry_epoch` bump
/// pushes exactly one of these so the journal is never missing a step.
struct GeometryDelta {
    epoch: u64,
    changes: Vec<(Handle, ChangeKind)>,
    /// Cache-category membership captured immediately before a Removed entity
    /// leaves the document. Presence with value 0 means "known unrelated";
    /// absence means the caller removed it outside the tracked primitives and
    /// consumers must remain conservative.
    removed_categories: HashMap<Handle, u16>,
    full: bool,
    visibility_only: bool,
    /// Only the view inside a floating viewport moved. Its paper frame is unchanged.
    viewport_camera_only: bool,
    /// For a hide-only change, only these block users can need replacement
    /// pick geometry. Direct entities are filtered by visibility on query.
    hide_pick_replacements: Option<Vec<Handle>>,
}

/// The desk a paper layout lays its sheet on — the surface visible around the
/// page. Distinct from both the page (`paper_bg_color`) and the model canvas
/// (`bg_color`); if the desk took either of those colours the page edge would
/// vanish into its own surround.
pub const PAPER_DESK_COLOR: [f32; 4] = [138.0 / 255.0, 138.0 / 255.0, 138.0 / 255.0, 1.0];

const CACHE_CATEGORY_ANNOTATIVE: u16 = 1 << 0;
const CACHE_CATEGORY_HATCH: u16 = 1 << 1;
const CACHE_CATEGORY_WIPEOUT: u16 = 1 << 2;
const CACHE_CATEGORY_IMAGE: u16 = 1 << 3;
const CACHE_CATEGORY_MESH: u16 = 1 << 4;
const CACHE_CATEGORY_INTERACTION: u16 = 1 << 5;
const CACHE_CATEGORY_TEXT: u16 = 1 << 6;
const CACHE_CATEGORY_INSERT_HATCH: u16 = 1 << 7;

/// Snap points of the solids inside each block definition, by entity.
type BlockSolidSnaps =
    HashMap<Handle, Vec<(glam::DVec3, crate::scene::model::wire_model::SnapHint)>>;

/// Mutable assembly metadata for one resident wire set. Keeping entity ranges
/// beside the flat render Vec lets a one-entity edit splice that run directly;
/// rebuilding this directory by grouping every WireModel was the dominant
/// edit-time CPU cost on dense drawings.
#[derive(Clone)]
pub struct ResidentWireSet {
    estimated_bytes: usize,
    epoch: u64,
    gen: u64,
    /// [`resident_touch`] stamp of the last build or reuse: pruning gives up
    /// the least recently used set first.
    used: std::cell::Cell<u64>,
    wires: Arc<Vec<WireModel>>,
    /// The block's plain points, which have neither a wire, a run in
    /// `layout` nor a memo entry.
    points: Arc<point_table::PointTable>,
    layout: Option<ResidentWireLayout>,
    /// The block the set draws.
    block: Handle,
    /// Neither viewport-frozen layers, a viewport style nor a layer walk
    /// filtered it: every visible entity of `block` is in it.
    unfiltered: bool,
    /// [`Scene::resident_wire_family`]: sets of other annotation scales it
    /// can be derived from.
    family: u64,
    /// [`Scene::annotation_context`] its annotative content was drawn in.
    annotation: (u32, Option<Handle>),
}

impl ResidentWireSet {
    fn view(&self) -> WireSet {
        WireSet::new(Arc::clone(&self.wires), Arc::clone(&self.points))
    }

    /// What the set holds, for the budgets that drive eviction.
    fn bytes(&self) -> usize {
        self.estimated_bytes + self.points.heap_bytes()
    }
}

/// Monotonic stamp for [`ResidentWireSet::used`].
fn resident_touch() -> u64 {
    static TOUCH: AtomicU64 = AtomicU64::new(0);
    TOUCH.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone)]
pub struct ResidentWireLayout {
    /// Entity handles in final submission order. A temporarily hidden entity
    /// remains here with no range so grip commit can restore it in place.
    order: Vec<Handle>,
    /// Flat wire range `(start, len)` for each currently visible entity.
    ranges: slot_table::RunRanges,
    /// Blanked ranges retained in the flat Vec. Undo/Redo and grip hide/show can
    /// restore a same-shaped entity in place without shifting every later run.
    vacant: slot_table::RunRanges,
    /// Number of blank WireModel slots currently retained. Excessive waste
    /// triggers the normal full-build compaction fallback.
    tombstoned_wires: usize,
    /// First synthesized marker wire. Markers have no entity handle and remain
    /// at the tail while entity runs are inserted/removed before them.
    marker_start: usize,
    grip_bounds: Vec<[f32; 4]>,
}

/// One memoized entity tessellation.
#[derive(Clone)]
pub enum MemoRun {
    /// The wires themselves: an entity with no run in the backing set
    /// (hidden, or tessellated after the set was built).
    Owned(Arc<Vec<WireModel>>),
    /// Still valid, and the same wires the backing resident set holds for the
    /// entity at `start..start + len`, so they are kept once instead of twice
    /// (#1542). The run carries its slots itself: the backing keeps no range
    /// directory of its own beside the memo's (#4429).
    InSet { start: u32, len: u32 },
    /// Tessellated into the resident set being built, which becomes the
    /// backing when it is done; until then the run reads as a miss.
    Pending,
}

impl MemoRun {
    /// An `InSet` run over the resident slots `(start, len)`; `None` for a
    /// range past what the run stores, which the caller then keeps no run for.
    pub fn in_set((start, len): (usize, usize)) -> Option<MemoRun> {
        Some(MemoRun::InSet {
            start: u32::try_from(start).ok()?,
            len: u32::try_from(len).ok()?,
        })
    }

    /// The slots of an `InSet` run in `set`, when they are all there.
    fn slots(start: u32, len: u32, set: &[WireModel]) -> Option<&[WireModel]> {
        let start = start as usize;
        set.get(start..start.checked_add(len as usize)?)
    }
}

/// The resident set `MemoRun::InSet` runs live in. Held weakly so the set
/// stays uniquely owned and can be patched in place; `keep` holds a set an
/// abandoned patch took apart until the following full build has read it.
#[derive(Clone, Default)]
pub struct MemoBacking {
    set: std::sync::Weak<Vec<WireModel>>,
    keep: Option<Arc<Vec<WireModel>>>,
}

/// A resident memo kept aside while the background it was built under is not
/// the one shown: Model and a sheet each keep theirs, where a switch dropped
/// every reference, dimension and table run (38k of 94k entities on a large
/// sheet set) and re-tessellated them on the first build after it.
#[derive(Clone)]
pub struct ParkedMemo {
    memo: slot_table::MemoRuns,
    backing: MemoBacking,
    /// The content generation of the backing set when parked; its `InSet`
    /// runs are read back only from that very content.
    backing_gen: Option<u64>,
    parts: (u64, u64, u64),
    atlas: u64,
    complex_lt: u64,
    epoch: u64,
    drops: u64,
}

/// The content generation of the resident set `backing` reads from, if that
/// set is still one of `sets`.
fn backing_gen(sets: &HashMap<u64, ResidentWireSet>, backing: &MemoBacking) -> Option<u64> {
    let set = backing.set.as_ptr();
    (backing.set.strong_count() > 0)
        .then(|| sets.values().find(|candidate| std::ptr::eq(Arc::as_ptr(&candidate.wires), set)))
        .flatten()
        .map(|candidate| candidate.gen)
}

/// [`Memos::instanced_fills`]: the walk's inputs, the scale apart.
#[derive(Clone)]
pub(crate) struct InstancedFills {
    pub(crate) epoch: u64,
    pub(crate) scale: Option<Handle>,
    pub(crate) fills: Arc<Vec<(Handle, HatchModel)>>,
    /// The model's fills with nothing frozen: what the Model tab and every
    /// viewport freezing nothing draw, and what one freezing layers derives
    /// its fills from. Kept over a layout switch and over the memo's bound.
    pub(crate) model: bool,
}

/// A memoized run resolved to its wires.
pub enum MemoHit {
    Owned(Arc<Vec<WireModel>>),
    Slice(Arc<Vec<WireModel>>, usize, usize),
}

impl MemoHit {
    fn wires(&self) -> &[WireModel] {
        match self {
            MemoHit::Owned(wires) => wires,
            MemoHit::Slice(set, start, len) => &set[*start..*start + *len],
        }
    }
}

/// Hands the set an abandoned resident patch was taking apart back to the
/// memo, whose `InSet` runs still read from it.
struct ReclaimOnDecline<'a> {
    scene: &'a Scene,
    wires: Option<Vec<WireModel>>,
    backed: bool,
}

impl Drop for ReclaimOnDecline<'_> {
    fn drop(&mut self) {
        if let Some(wires) = self.wires.take() {
            if self.backed {
                self.scene.keep_memo_backing(wires);
            }
        }
    }
}

/// Coalesced geometry-journal replay for the overlay base, keyed by (base
/// epoch, geometry epoch, space key): the journal changes themselves.
type OverlayChanges = (u64, u64, u64, Arc<Vec<(Handle, ChangeKind)>>);

/// What a query needs from the immutable overlay base: (base epoch, base
/// index, geometry-journal changes since it).
type OverlayBase = (
    u64,
    Arc<crate::scene::pick::interaction_index::InteractionIndex>,
    Arc<Vec<(Handle, ChangeKind)>>,
);

/// Geometry and lookup tables for the live journal overlay. The ranges retain
/// each source entity's tessellation across subsequent geometry epochs.
struct InteractionOverlayIndex {
    epoch: u64,
    base_epoch: u64,
    space: u64,
    wires: Arc<Vec<WireModel>>,
    index: Arc<crate::scene::pick::interaction_index::InteractionIndex>,
    ranges: HashMap<Handle, std::ops::Range<usize>>,
    slots: HashMap<(u64, u32), u32>,
}

/// A zero-copy overlay gather: shared wire runs plus the base and changed
/// slot maps remapping `(handle, ordinal)` keys onto run slots.
type OverlayGather = (
    Arc<crate::snap::wire_source::SharedWireRuns>,
    HashMap<(u64, u32), u32>,
    HashMap<(u64, u32), u32>,
);

/// Kill-switch: `OCS_NO_RESIDENT_MEMO` reverts the resident set to the old
/// full re-tessellation on every edit, in case a mutation site is ever found
/// that edits geometry without dropping its handle from the memo.
fn resident_memo_enabled() -> bool {
    static EN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *EN.get_or_init(|| std::env::var("OCS_NO_RESIDENT_MEMO").is_err())
}

/// Kill-switch: `OCS_NO_RESIDENT_PATCH` assembles every resident set in full
/// after each edit instead of patching the changed entities into it, so a
/// patched frame can be compared with a full build.
fn resident_patch_enabled() -> bool {
    static EN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *EN.get_or_init(|| std::env::var("OCS_NO_RESIDENT_PATCH").is_err())
}

#[derive(Clone)]
pub struct PreparedOpenGeometry {
    dependency_index: Option<Arc<SceneDependencyIndex>>,
    pub wires: WireSet,
    pub interaction_index: Option<Arc<crate::scene::pick::interaction_index::InteractionIndex>>,
    /// Loader-computed spatial entity index, re-stamped by the receiving scene.
    pub entity_index: Option<EntityIndex>,
    /// Loader tessellations and their guard; a state mismatch clears the memo.
    pub tess_memo: slot_table::MemoRuns,
    pub tess_memo_backing: MemoBacking,
    pub tess_guard: u64,
    pub tess_guard_parts: Option<(u64, u64, u64)>,
    /// The SDF atlas generation the loader's memo was built under.
    pub tess_atlas: u64,
    /// The loader's submission-order layout for `wires`.
    ///
    /// Without it the installed set has `layout: None`, and `try_resident_patch`
    /// refuses any set that has none — so the first edit after opening a file
    /// could never patch and rebuilt the whole wire assembly instead.
    pub resident_layout: Option<ResidentWireLayout>,
    /// Loader block definitions; the receiving scene supplies its own epoch.
    pub block_defns: Vec<(u64, Arc<cache::block_cache::BlockCache>)>,
    /// Loader-computed draw-order map, re-stamped by the receiving scene.
    pub draw_depths: Option<DrawDepthCache>,
    /// Loader-computed hatch picking index with the interaction space it was
    /// built for; a receiving scene in another space rebuilds its own.
    pub handle_index: Option<(
        u64,
        Arc<crate::scene::pick::interaction_index::InteractionHandleIndex>,
    )>,
    /// Placed block hatches already built as input to the loader's handle index.
    insert_hatches: Option<(u64, Arc<HashMap<Handle, Vec<HatchModel>>>)>,
    /// The complex-linetype factor the loader's memo was built under.
    tess_complex_lt: u64,
    /// The saved paper layout's first frame, when the drawing opens on one.
    pub sheet_ready: Option<Box<PreparedSheet>>,
}

/// Reports how much of the first view's geometry is built, 0..=1000.
pub type OpenGeometryProgress = Arc<dyn Fn(u16) + Send + Sync>;

/// `progress` for part `part` of `parts` equal ones.
#[cfg(not(target_arch = "wasm32"))]
fn progress_part(progress: &OpenGeometryProgress, part: usize, parts: usize) -> OpenGeometryProgress {
    let progress = Arc::clone(progress);
    Arc::new(move |value| progress(((part * 1000 + value as usize) / parts) as u16))
}

/// Builds the saved paper layout's viewports on the opening worker.
#[cfg(not(target_arch = "wasm32"))]
struct SheetPrewarmJob {
    document: Document,
    hatches: HashMap<Handle, HatchModel>,
    meshes: HashMap<Handle, MeshLodSet>,
    block_meshes: HashMap<Handle, MeshLodSet>,
    pending_meshes: std::collections::HashSet<Handle>,
    local_extent_max: f32,
    local_center: [f64; 2],
    model_bg: [f32; 4],
    paper_bg: [f32; 4],
    sheet: String,
    progress: Option<OpenGeometryProgress>,
}

/// Saved-layout geometry for [`Scene::install_prepared_sheet`].
#[derive(Clone)]
pub struct PreparedSheet {
    paper_bg: [f32; 4],
    /// The keys of the first sheet's sets: the ones whose GPU copies are
    /// built ahead too.
    primary: HashSet<u64>,
    /// The drawing's 3D faces, which the view draws apart from the wires.
    face3d: Arc<rustc_hash::FxHashSet<u64>>,
    /// The fills of block references and the fill pick index of each of its
    /// viewports entered, by interaction space: the first hover in one built
    /// them on the UI thread (~115 ms).
    fill_hatches: Vec<(u64, Arc<HashMap<Handle, Vec<HatchModel>>>)>,
    fill_indexes: Vec<(u64, Arc<crate::scene::pick::interaction_index::InteractionHandleIndex>)>,
    sets: Vec<(u64, ResidentWireSet)>,
    fills: Vec<((Handle, String, u64), Arc<Vec<HatchModel>>)>,
    wipeouts: Vec<((Handle, String, u64), Arc<Vec<HatchModel>>)>,
    meshes: Vec<((Handle, String, u64), Arc<MeshList>)>,
    block_defns: Vec<(u64, Arc<cache::block_cache::BlockCache>)>,
    /// The worker's resident memo, built under the paper background.
    memo: Option<Box<ParkedMemo>>,
    /// Its walks for fills placed through references, by inputs.
    instanced_fills: Vec<(u64, InstancedFills)>,
    /// [`Scene::scale_reaching_blocks`] of the drawing it prepared.
    scale_reaching_blocks: Option<Arc<HashSet<String>>>,
}

impl std::fmt::Debug for PreparedSheet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedSheet").field("sets", &self.sets.len()).finish()
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl SheetPrewarmJob {
    fn run(self) -> PreparedSheet {
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let mut scene = Scene::new();
        scene.session.document = self.document;
        scene.models.hatches = self.hatches;
        scene.models.meshes = self.meshes;
        scene.models.block_meshes = self.block_meshes;
        scene.models.pending_meshes = self.pending_meshes;
        scene.display_settings.local_extent_max = self.local_extent_max;
        scene.display_settings.local_center = self.local_center;
        scene.view_state.bg_color = self.model_bg;
        scene.view_state.paper_bg_color = self.paper_bg;
        scene.sync_annotation_scale_from_header();
        // Enter the saved layout so its PSLTSCALE and frozen layers determine
        // the keys used by the receiving scene.
        scene.set_current_layout(self.sheet);
        let viewports = scene.paper_viewport_handles().2;
        // The sheet itself, then each of its viewports drawn and made ready
        // to pick in.
        let part = |scene: &Scene, index: usize| {
            let progress = self.progress.as_ref().map(|p| progress_part(p, index, 2 * viewports.len() + 1));
            if let Some(progress) = &progress {
                progress(0);
            }
            *scene.tessellation.open_progress.borrow_mut() = progress;
        };
        part(&scene, 0);
        let _ = scene.paper_sheet_wires_arc();
        for (index, &viewport) in viewports.iter().enumerate() {
            part(&scene, index + 1);
            let _ = scene.model_wires_for_viewport_arc(viewport, 0.0);
            let frozen = scene.viewport_hidden_handles(viewport);
            let _ = scene.hatch_models_for_viewport(viewport, &frozen, false);
            let _ = scene.wipeout_models_for_viewport(viewport, &frozen);
            let _ = scene.meshes_for_viewport(viewport, &frozen);
        }
        for (index, &viewport) in viewports.iter().enumerate() {
            part(&scene, viewports.len() + 1 + index);
            scene.session.active_viewport = Some(viewport);
            scene.warm_interaction_caches();
        }
        scene.session.active_viewport = None;
        let primary = scene.tessellation.resident_wire_sets.borrow().keys().copied().collect();
        let fill_hatches = std::mem::take(&mut *scene.caches.insert_hatch_cache.borrow_mut())
            .into_iter()
            .map(|(_, space, hatches)| (space, hatches))
            .collect();
        let fill_indexes = std::mem::take(&mut *scene.caches.interaction_handle_index_cache.borrow_mut())
            .into_iter()
            .map(|(_, space, index)| (space, index))
            .collect();
        let sets = scene
            .tessellation
            .resident_wire_sets
            .borrow_mut()
            .drain()
            .filter(|(_, set)| set.layout.is_some())
            .collect();
        let fills = std::mem::take(&mut *scene.caches.frozen_hatch_cache.borrow_mut())
            .into_iter()
            .map(|(key, (_, _, arc))| (key, arc))
            .collect();
        let wipeouts = std::mem::take(&mut *scene.caches.frozen_wipeout_cache.borrow_mut())
            .into_iter()
            .map(|(key, (_, arc))| (key, arc))
            .collect();
        let meshes = std::mem::take(&mut *scene.caches.frozen_mesh_cache.borrow_mut())
            .into_iter()
            .map(|(key, (_, arc))| (key, arc))
            .collect();
        let block_defns = std::mem::take(&mut *scene.caches.block_defn_cache.borrow_mut())
            .into_iter()
            .map(|(key, (_epoch, cache))| (key, cache))
            .collect();
        if let Some(started) = started {
            crate::perf_record!(
                "[perf] sheet-prewarm {:.1}ms viewports={}",
                started.elapsed().as_secs_f64() * 1000.0,
                viewports.len(),
            );
        }
        let face3d = Arc::new(
            scene
                .session
                .document
                .entities()
                .filter_map(|entity| match entity {
                    EntityType::Face3D(face) => Some(face.common.handle.value()),
                    _ => None,
                })
                .collect(),
        );
        let memo = scene.tessellation.resident_tess_guard_parts.get().map(|parts| {
            Box::new(ParkedMemo {
                memo: std::mem::take(&mut *scene.tessellation.resident_tess_memo.borrow_mut()),
                backing: std::mem::take(&mut *scene.tessellation.resident_memo_backing.borrow_mut()),
                backing_gen: None,
                parts,
                atlas: scene.tessellation.resident_tess_atlas.get(),
                complex_lt: scene.tessellation.resident_tess_complex_lt.get(),
                epoch: 0,
                drops: 0,
            })
        });
        let instanced_fills = std::mem::take(&mut *scene.memos.instanced_fills.borrow_mut())
            .into_iter()
            .collect();
        // What a new viewport scale re-walks: ready before it is asked for.
        let scale_reaching_blocks = Some(scene.scale_reaching_blocks());
        PreparedSheet {
            paper_bg: self.paper_bg,
            primary,
            face3d,
            fill_hatches,
            fill_indexes,
            sets,
            fills,
            wipeouts,
            meshes,
            block_defns,
            memo,
            instanced_fills,
            scale_reaching_blocks,
        }
    }
}

impl std::fmt::Debug for PreparedOpenGeometry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedOpenGeometry")
            .field("wires", &self.wires.len())
            .field("interaction_index", &self.interaction_index.is_some())
            .field("tess_memo", &self.tess_memo.len())
            .field("block_defns", &self.block_defns.len())
            .finish()
    }
}

/// Cached Face3D partition and the positions occupied by faces in its source.
type FaceWireSplit = (Arc<Vec<WireModel>>, Option<Arc<Vec<WireModel>>>, Arc<Vec<usize>>);

#[derive(Debug)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub struct WireGpuPatch {
    pub preserve_hidden: bool,
    pub changes: Arc<Vec<(Handle, ChangeKind)>>,
    pub runs: Arc<HashMap<Handle, Arc<Vec<WireModel>>>>,
    pub index_edits: Arc<Vec<WireIndexEdit>>,
    pub new_handles_are_suffix: bool,
    /// Whether Face3D / generic fill buffers can differ after this patch.
    pub face_pass_changed: bool,
    /// Whether block-text GPU buffers can differ after this patch.
    pub text_pass_changed: bool,
    /// `index_edits` do not address the set drawn (a viewport's set with
    /// its frozen layers left out): rebuild the handle index instead.
    pub rebuild_handle_index: bool,
}

impl WireGpuPatch {
    /// This patch for a set cut from the one it was made for (a drawing's
    /// lines without its 3D faces): the same changes, but the index edits
    /// address the source set, so the drawn set's handle index is rebuilt.
    pub fn for_derived_set(self: Arc<Self>) -> Arc<Self> {
        if self.rebuild_handle_index {
            return self;
        }
        Arc::new(WireGpuPatch {
            preserve_hidden: self.preserve_hidden,
            changes: Arc::clone(&self.changes),
            runs: Arc::clone(&self.runs),
            index_edits: Arc::new(Vec::new()),
            new_handles_are_suffix: self.new_handles_are_suffix,
            face_pass_changed: self.face_pass_changed,
            text_pass_changed: self.text_pass_changed,
            rebuild_handle_index: true,
        })
    }

    /// This patch for the shared base cut of its walked complex linetypes
    /// ([`WireModel::follows_scale`]): each view draws those from its overlay,
    /// so a changed reference must not bring them back into the base.
    pub fn for_base_without_walks(self: Arc<Self>) -> Arc<Self> {
        let derived = self.for_derived_set();
        if !derived.runs.values().any(|run| run.iter().any(WireModel::follows_scale)) {
            return derived;
        }
        let runs = derived
            .runs
            .iter()
            .map(|(handle, run)| {
                let run = if run.iter().any(WireModel::follows_scale) {
                    Arc::new(run.iter().filter(|wire| !wire.follows_scale()).cloned().collect())
                } else {
                    Arc::clone(run)
                };
                (*handle, run)
            })
            .collect();
        Arc::new(WireGpuPatch {
            preserve_hidden: derived.preserve_hidden,
            changes: Arc::clone(&derived.changes),
            runs: Arc::new(runs),
            index_edits: Arc::clone(&derived.index_edits),
            new_handles_are_suffix: derived.new_handles_are_suffix,
            face_pass_changed: derived.face_pass_changed,
            text_pass_changed: derived.text_pass_changed,
            rebuild_handle_index: true,
        })
    }
}

/// Combine consecutive resident edits when they happen before the renderer
/// prepares a frame. A single point acceptance can add a line and then update
/// it again while inferred constraints are applied; exposing only the final
/// patch would leave the GPU arena one version behind and force a full rebuild.
fn compose_wire_gpu_patches(first: &WireGpuPatch, second: WireGpuPatch) -> WireGpuPatch {
    use std::collections::HashMap as StdHashMap;

    let mut change_slots = StdHashMap::with_capacity(first.changes.len() + second.changes.len());
    let mut changes = Vec::with_capacity(first.changes.len() + second.changes.len());
    for &(handle, kind) in first.changes.iter() {
        change_slots.insert(handle, changes.len());
        changes.push((handle, kind));
    }
    for &(handle, next_kind) in second.changes.iter() {
        if let Some(&slot) = change_slots.get(&handle) {
            let prior_kind = changes[slot].1;
            changes[slot].1 = match (prior_kind, next_kind) {
                // The renderer's base set never contained this handle, so an
                // add followed by a remove has no net geometry change.
                (ChangeKind::Added, ChangeKind::Removed) => ChangeKind::Removed,
                (ChangeKind::Added, _) => ChangeKind::Added,
                (ChangeKind::Removed, ChangeKind::Removed) => ChangeKind::Removed,
                (ChangeKind::Removed, _) => ChangeKind::Modified,
                (ChangeKind::Modified, ChangeKind::Removed) => ChangeKind::Removed,
                (ChangeKind::Modified, _) => ChangeKind::Modified,
                (ChangeKind::Record, next) => next,
            };
        } else {
            change_slots.insert(handle, changes.len());
            changes.push((handle, next_kind));
        }
    }

    let mut runs = (*first.runs).clone();
    for &(handle, kind) in second.changes.iter() {
        if matches!(kind, ChangeKind::Removed) {
            runs.remove(&handle);
        } else if let Some(run) = second.runs.get(&handle) {
            runs.insert(handle, Arc::clone(run));
        } else {
            runs.remove(&handle);
        }
    }

    let mut index_slots =
        StdHashMap::with_capacity(first.index_edits.len() + second.index_edits.len());
    let mut index_edits = Vec::with_capacity(first.index_edits.len() + second.index_edits.len());
    for &edit in first.index_edits.iter() {
        index_slots.insert(edit.handle, index_edits.len());
        index_edits.push(edit);
    }
    for &edit in second.index_edits.iter() {
        if let Some(&slot) = index_slots.get(&edit.handle) {
            index_edits[slot].new_len = edit.new_len;
            index_edits[slot].visible = edit.visible;
        } else {
            index_slots.insert(edit.handle, index_edits.len());
            index_edits.push(edit);
        }
    }

    WireGpuPatch {
        preserve_hidden: first.preserve_hidden && second.preserve_hidden,
        changes: Arc::new(changes),
        runs: Arc::new(runs),
        index_edits: Arc::new(index_edits),
        new_handles_are_suffix: first.new_handles_are_suffix && second.new_handles_are_suffix,
        face_pass_changed: first.face_pass_changed || second.face_pass_changed,
        text_pass_changed: first.text_pass_changed || second.text_pass_changed,
        rebuild_handle_index: first.rebuild_handle_index || second.rebuild_handle_index,
    }
}

#[cfg(test)]
mod wire_gpu_patch_tests;

#[derive(Clone, Copy, Debug)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub struct WireIndexEdit {
    pub handle: Handle,
    pub start: usize,
    pub old_len: usize,
    pub new_len: usize,
    /// Whether the handle should exist in the selection/text slot index after
    /// the physical edit. Tombstoning keeps `old_len == new_len` but removes it
    /// from the index; restoring the vacant range adds it back without a shift.
    pub visible: bool,
}

/// An entity's place in its block's draw order. The key that puts it there is
/// its own handle, or the one [`slot_table::DrawDepthKeys`] holds for it when
/// `moved`: a key in every entry was a third of it (#4429).
#[derive(Clone, Copy)]
struct DrawDepthEntry {
    handle: u64,
    label: i32,
    /// Half the gap to the neighbours, at least 1; negative for an entity the
    /// block's sort table files under another key ([`Self::moved`]).
    signed_half_label: i32,
}

impl DrawDepthEntry {
    fn new(handle: u64, label: i32, half_label: i32, moved: bool) -> Self {
        debug_assert!(half_label > 0);
        Self {
            handle,
            label,
            signed_half_label: if moved { -half_label } else { half_label },
        }
    }

    fn half_label(&self) -> i32 {
        self.signed_half_label.abs()
    }

    fn moved(&self) -> bool {
        self.signed_half_label < 0
    }

    /// What the order is sorted by: the effective key, then the handle.
    fn sort_key(&self, keys: &slot_table::DrawDepthKeys) -> (u64, u64) {
        let key = if self.moved() { keys.get(&self.handle).copied() } else { None };
        (key.unwrap_or(self.handle), self.handle)
    }

    fn depth(&self) -> [f32; 2] {
        draw_depth_value(self.label, self.half_label())
    }
}

// Stable order-maintenance labels. Initial builds occupy the middle half of
// this space, leaving 200 million units at either end. New CAD handles are
// monotonic, so ordinary Add extends with the existing label stride without
// changing any sibling's clip-z bias. The large integer domain preserves enough
// f32 separation for nested block children even in very large drawings.
// Deleted entries remain as tombstones so Undo/Redo restores the same slot.
const DRAW_DEPTH_LABEL_MIN: i32 = -1_000_000_000;
const DRAW_DEPTH_LABEL_MAX: i32 = 1_000_000_000;
const DRAW_DEPTH_INITIAL_MIN: i32 = -800_000_000;
const DRAW_DEPTH_INITIAL_MAX: i32 = 800_000_000;
const DRAW_DEPTH_LABEL_SCALE: f32 = 1.0 / 1_073_741_824.0;
// Label stride for a block that starts empty and grows by Add: wide enough for
// the depth buffer to keep neighbours apart (about 80 steps of a 24-bit buffer
// at the default draw-order scale), and narrow enough to leave room for
// thousands of Adds before a full rebuild.
const DRAW_DEPTH_EMPTY_BLOCK_STRIDE: i32 = 1 << 18;

/// Labels map into (0, 2): draw order only ever moves 2D geometry towards
/// the camera. A negative bias pushed lines lying on a solid's face behind
/// that face in shaded views (#3119); 0 stays the true depth of 3D geometry.
/// The scale stays 2^-30 so neighbours (and a block's text over its own
/// wipeout) keep their depth separation (#3138).
/// Keep `entry` as its space's (`.1`) cached value, newest last, among the few
/// spaces a session moves between (model, the viewports of a sheet).
fn keep_by_space<T>(cache: &mut Vec<(u64, u64, T)>, entry: (u64, u64, T)) {
    cache.retain(|(_, space, _)| *space != entry.1);
    cache.push(entry);
    let excess = cache.len().saturating_sub(CACHED_SPACES);
    cache.drain(..excess);
}

/// Values built ahead for other spaces, taken only into free places and as
/// the oldest, never over what the cache holds for a space.
fn offer_by_space<T>(cache: &mut Vec<(u64, u64, T)>, epoch: u64, offered: Vec<(u64, T)>) {
    for (space, value) in offered {
        if cache.len() < CACHED_SPACES && !cache.iter().any(|(_, held, _)| *held == space) {
            cache.insert(0, (epoch, space, value));
        }
    }
}

const CACHED_SPACES: usize = 4;

/// One depth entry's share of the order-independent fingerprint of a depth map.
fn draw_depth_entry_print(handle: u64, depth: [f32; 2]) -> u64 {
    let mut x = handle ^ (u64::from(depth[0].to_bits()) << 32) ^ u64::from(depth[1].to_bits()).rotate_left(17);
    // splitmix64 finaliser: entries must not cancel each other in the sum.
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn draw_depth_value(label: i32, half_label: i32) -> [f32; 2] {
    [
        (label as i64 + (1_i64 << 30)) as f32 * DRAW_DEPTH_LABEL_SCALE,
        half_label as f32 * DRAW_DEPTH_LABEL_SCALE,
    ]
}

fn seed_draw_depth_entries(order: Vec<(u64, u64)>) -> Vec<DrawDepthEntry> {
    let count = order.len();
    let middle_capacity =
        (DRAW_DEPTH_INITIAL_MAX as i64 - DRAW_DEPTH_INITIAL_MIN as i64 - 1) as usize;
    let (low, high) = if count <= middle_capacity {
        (DRAW_DEPTH_INITIAL_MIN, DRAW_DEPTH_INITIAL_MAX)
    } else {
        (DRAW_DEPTH_LABEL_MIN, DRAW_DEPTH_LABEL_MAX)
    };
    let span = high as i64 - low as i64;
    let step = (span / (count as i64 + 1)).max(1);
    // Not collected: that would reuse the room `order` grew into, up to twice
    // what the entries take.
    let mut entries = Vec::with_capacity(count);
    entries.extend(order.into_iter().enumerate().map(|(index, (handle, effective))| {
        DrawDepthEntry::new(
            handle,
            (low as i64 + step * (index as i64 + 1)) as i32,
            (step / 2).max(1) as i32,
            effective != handle,
        )
    }));
    entries
}

fn inserted_draw_depth_label(
    order: &[DrawDepthEntry],
    position: usize,
    remaining: usize,
) -> Option<(i32, i32)> {
    match (
        position.checked_sub(1).and_then(|index| order.get(index)),
        order.get(position),
    ) {
        // A block that starts empty grows from the low end of the initial range
        // by a fixed stride. A (0, 1) seed spaced a new drawing's entities two
        // labels apart, too close for the depth buffer, so draw order, masks
        // and wipeouts had no effect in it.
        (None, None) => Some((DRAW_DEPTH_INITIAL_MIN, DRAW_DEPTH_EMPTY_BLOCK_STRIDE / 2)),
        (Some(left), None) => {
            // With a single entry there is no previous gap to repeat (index
            // `position - 2` would be `left` itself, giving a zero stride), so
            // fall back to the entry's reserved half gap.
            let stride = position
                .checked_sub(2)
                .and_then(|index| order.get(index))
                .map(|previous| left.label - previous.label)
                .unwrap_or(left.half_label().saturating_mul(2))
                .max(1);
            // A sparse block (a sheet's few viewports) repeating its seed
            // stride ran out of range after an addition or two, and every
            // later one relabelled the whole drawing (~60 ms) and rebuilt each
            // viewport's buffers. Its tail grows by the empty-block stride,
            // sharing half the room left among the remaining checkout copies.
            let room = (DRAW_DEPTH_LABEL_MAX as i64 - left.label as i64) / 2 / (remaining as i64 + 1);
            let stride = (stride as i64).min(DRAW_DEPTH_EMPTY_BLOCK_STRIDE as i64).min(room) as i32;
            if stride < 1 {
                return None;
            }
            let label = left.label.checked_add(stride)?;
            (label <= DRAW_DEPTH_LABEL_MAX).then_some((label, (stride / 2).max(1)))
        }
        (None, Some(right)) => {
            let stride = order
                .get(1)
                .map(|next| next.label - right.label)
                .unwrap_or(right.half_label().saturating_mul(2))
                .max(1);
            // As at the tail.
            let room = (right.label as i64 - DRAW_DEPTH_LABEL_MIN as i64) / 2;
            let stride = (stride as i64).min(DRAW_DEPTH_EMPTY_BLOCK_STRIDE as i64).min(room) as i32;
            if stride < 1 {
                return None;
            }
            let label = right.label.checked_sub(stride)?;
            (label >= DRAW_DEPTH_LABEL_MIN).then_some((label, (stride / 2).max(1)))
        }
        (Some(left), Some(right)) if right.label - left.label > 1 => {
            let label = left.label + (right.label - left.label) / 2;
            let nearest = (label - left.label).min(right.label - label);
            Some((label, (nearest / 2).max(1)))
        }
        _ => None,
    }
}

/// The entry of `handle` in a block's order, which is sorted by effective key
/// and then by handle. `keys` says where an entity the sort table moved was
/// filed, so it is searched for like any other.
fn draw_depth_entry<'a>(
    order: &'a [DrawDepthEntry],
    keys: &slot_table::DrawDepthKeys,
    handle: u64,
) -> Option<&'a DrawDepthEntry> {
    let effective = keys.get(&handle).copied().unwrap_or(handle);
    order
        .binary_search_by_key(&(effective, handle), |entry| entry.sort_key(keys))
        .ok()
        .map(|index| &order[index])
}

/// The draw order table of `block`, by its extension dictionary.
fn sort_table(
    doc: &document::Document,
    block: Handle,
) -> Option<&document::objects::SortEntitiesTable> {
    use document::objects::{ObjectType, SortEntitiesTable};
    let ObjectType::Dictionary(dictionary) = doc.objects.get(&doc.extension_dictionary_handle(block)?)? else {
        return None;
    };
    let (_, table) = dictionary
        .entries
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(SortEntitiesTable::DICTIONARY_KEY))?;
    match doc.objects.get(table)? {
        ObjectType::SortEntitiesTable(table) => Some(table),
        _ => None,
    }
}

/// The block whose order holds `handle`'s entry, removed entities' tombstones
/// included: the one `owners` lists, or else the cache's home block when its
/// order has the entity.
fn draw_depth_owner(cache: &DrawDepthCache, handle: u64) -> Option<Handle> {
    cache.owners.get(&handle).copied().or_else(|| {
        let order = cache.blocks.get(&cache.home)?;
        draw_depth_entry(order, &cache.keys, handle).map(|_| cache.home)
    })
}

/// The block whose entities [`draw_depth_owner`] finds without an `owners`
/// entry: the one with the most of them. That is model space in most
/// drawings, but a drawing laid out on a sheet or in one large block holds
/// nearly all of its entities there instead (#4429).
fn draw_depth_home<V>(blocks: &HashMap<Handle, Vec<V>>, model: Handle) -> Handle {
    blocks
        .iter()
        .max_by_key(|(block, order)| (order.len(), **block == model, block.value()))
        .map_or(model, |(block, _)| *block)
}

/// Objects drawn at their true depth instead of their place in the order.
fn keeps_true_depth(entity: &EntityType) -> bool {
    matches!(
        entity,
        EntityType::Solid3D(_)
            | EntityType::Region(_)
            | EntityType::Body(_)
            | EntityType::Surface(_)
            | EntityType::Mesh(_)
            | EntityType::PolygonMesh(_)
            | EntityType::PolyfaceMesh(_)
    )
}

#[derive(Clone)]
pub struct DrawDepthCache {
    epoch: u64,
    /// Only the first depth rebuild for this exact xref reload may keep
    /// unchanged placements. Any intervening geometry edit cancels it.
    refedit_reload: Option<u64>,
    depths: Arc<crate::scene::slot_table::DrawDepthMap>,
    /// The same for the objects that keep their true depth
    /// ([`keeps_true_depth`]) and the block references that can hold them:
    /// only the wireframes go by it.
    solids: Arc<crate::scene::slot_table::DrawDepthMap>,
    /// Per-block stable order labels, including deleted tombstones retained for
    /// symmetric Undo/Redo.
    blocks: HashMap<Handle, Vec<DrawDepthEntry>>,
    /// Reverse owner lookup retained across removal for tombstone restoration.
    /// Only the entities of other blocks than `home` are listed: those of
    /// `home`, nearly every entity of a large drawing, [`draw_depth_owner`]
    /// finds in its order (#4429).
    owners: slot_table::DrawDepthOwners,
    /// The effective keys of the entities, tombstones included, that a sort
    /// table files under another key than their handle.
    keys: slot_table::DrawDepthKeys,
    /// The block [`draw_depth_home`] chose when the cache was built. It stays
    /// for the cache's life, so a tombstone is looked up where it was filed.
    home: Handle,
}

struct PaperViewportCache {
    epoch: u64,
    layout: String,
    layout_block: Handle,
    sheet: Handle,
    content: Arc<Vec<Handle>>,
    paper_limits: Option<((f64, f64), (f64, f64))>,
}

struct PaperSheetRenderCache {
    epoch: u64,
    layout: String,
    selected: u64,
    paper_bg: [f32; 4],
    /// The sheet's annotation scale and whether its layout shows every scale:
    /// together they decide which annotative fills the sheet shows.
    annotation_scale: Option<Handle>,
    annotation_all_visible: bool,
    /// The layers the sheet viewport freezes (`Scene::sheet_frozen_layers`),
    /// as their signature.
    sheet_frozen: u64,
    hatches: Arc<Vec<HatchModel>>,
    /// The block references that placed fills in `hatches`: one repointed to
    /// a block without fills (BLOCKREPLACE) still changes them.
    fill_hosts: rustc_hash::FxHashSet<Handle>,
    wipeouts: Arc<Vec<HatchModel>>,
    images: Arc<Vec<ImageModel>>,
}

/// Bound on the geometry-delta ring. A consumer that fell more than this many
/// mutations behind (or predates the oldest retained delta) can't be replayed
/// and does a one-time full rebuild — the safe fallback, not a correctness hole.
const GEOMETRY_JOURNAL_CAP: usize = 256;
/// How long the record journal grows before it drops what is outdated.
const RECORD_JOURNAL_ROOM: usize = 1024;

/// Whether the persistent per-entity GPU wire arena (`OCS_WIRE_GPU_PATCH`) is
/// enabled — patches one entity's instance slab on an edit instead of rebuilding
/// the whole wire buffer. The render layer selects indexed-storage or packed
/// arena storage from the active device's wire pipeline.
#[cfg(not(target_arch = "wasm32"))]
pub fn wire_gpu_patch_enabled() -> bool {
    use std::sync::OnceLock;
    static ON: OnceLock<bool> = OnceLock::new();
    // On by default; `OCS_WIRE_GPU_PATCH=0` (or off / false / no) reverts to the
    // batched full-upload path as a kill-switch.
    *ON.get_or_init(|| {
        !matches!(
            std::env::var("OCS_WIRE_GPU_PATCH").ok().as_deref(),
            Some("0") | Some("off") | Some("false") | Some("no")
        )
    })
}
#[cfg(target_arch = "wasm32")]
pub fn wire_gpu_patch_enabled() -> bool {
    true
}

/// Whether a view keeps its frame when only navigation starts or stops
/// (`OCS_NAV_KEEP_FRAME`). On by default; `0` (or off / false / no) draws the
/// views again on both, as before, for comparisons.
#[cfg(not(target_arch = "wasm32"))]
pub fn nav_keeps_frame() -> bool {
    use std::sync::OnceLock;
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        !matches!(
            std::env::var("OCS_NAV_KEEP_FRAME").ok().as_deref(),
            Some("0") | Some("off") | Some("false") | Some("no")
        )
    })
}
#[cfg(target_arch = "wasm32")]
pub fn nav_keeps_frame() -> bool {
    true
}

/// Pre-built entity caches returned by [`build_derived_caches`].
/// Produced in the file-load background task so the UI thread only assigns.
#[derive(Debug, Clone)]
pub struct DerivedCaches {
    pub read_stats: Option<document::ReadStats>,
    pub source_sha256: Option<String>,
    pub local_extent_max: f32,
    pub local_center: [f64; 2],
    pub hatches: HashMap<Handle, HatchModel>,
    pub images: HashMap<Handle, ImageModel>,
    pub meshes: HashMap<Handle, MeshLodSet>,
    /// Block-definition solid meshes, block-local frame (instanced per INSERT). (#123)
    pub block_meshes: HashMap<Handle, MeshLodSet>,
    /// Solids the open did not mesh, largest first: built off the UI thread
    /// after the drawing shows ([`build_deferred_mesh`]).
    pub deferred_meshes: Vec<Handle>,
    /// One block solid already started on the loader, if it is still running.
    pub early_block_mesh: Option<EarlyBlockMesh>,
    /// Non-graphical DWG object relationships and Drawing-property rows.
    /// Prepared during file open so entity selection/deselection never scans
    /// the complete object store on the UI thread.
    pub object_data: crate::entities::object_data::ObjectDataCache,
    /// XREF resolution results produced by the loader worker. Keeping these in
    /// the open bundle prevents parsing and merging references on the UI thread.
    pub xrefs: Vec<crate::scene::xref_info::XrefInfo>,
    /// Model wire set and its spatial interaction index, prepared on the loader
    /// thread. Installing these prevents the first visible frame from paying a
    /// whole-drawing tessellation/index build while the progress overlay freezes.
    pub prepared_geometry: Option<PreparedOpenGeometry>,
    /// Background-thread open-phase timings in milliseconds (parse, purge,
    /// derived-cache build). Filled in by `open_path_with_phase`; surfaced in
    /// the open-complete breakdown log so open-time regressions are visible.
    pub timings: OpenTimings,
}

/// Build hatch / image / mesh caches from a document without needing `&mut Scene`.
/// Intended to run on a background thread during file load.
#[cfg(target_arch = "wasm32")]
pub fn build_derived_caches(doc: &Document) -> DerivedCaches {
    build_derived_caches_impl(doc, None, None, false)
}

/// Build open-time caches while reporting monotonic progress in 0..=10000.
///
/// The callback is UI-agnostic and may run from Rayon workers. Callers should
/// keep it cheap, normally just updating atomics.
#[cfg(not(target_arch = "wasm32"))]
pub fn build_derived_caches_with_progress(
    doc: &Document,
    progress: &(dyn Fn(u16) + Sync),
    material_base_dir: Option<&std::path::Path>,
) -> DerivedCaches {
    build_derived_caches_impl(doc, Some(progress), material_base_dir, false)
}

/// [`build_derived_caches_with_progress`] for an open that shows the drawing
/// before its heavy solids are meshed: those are listed in
/// [`DerivedCaches::deferred_meshes`] for [`build_deferred_mesh`] instead.
#[cfg(not(target_arch = "wasm32"))]
pub fn build_derived_caches_deferring_solids(
    doc: &Document,
    progress: &(dyn Fn(u16) + Sync),
    material_base_dir: Option<&std::path::Path>,
) -> DerivedCaches {
    build_derived_caches_impl(doc, Some(progress), material_base_dir, true)
}

/// A solid's ACIS data, for the solids the open may leave to a background job.
fn deferrable_acis(e: &EntityType) -> Option<&document::entities::AcisData> {
    match e {
        EntityType::Solid3D(solid) => Some(&solid.acis_data),
        EntityType::Body(body) => Some(&body.acis_data),
        EntityType::Surface(surface) => Some(&surface.acis_data),
        _ => None,
    }
}

fn acis_bytes(acis: &document::entities::AcisData) -> usize {
    acis.sat_data.len() + acis.sab_data.len()
}

/// A solid of more ACIS data than this is meshed after the drawing shows.
const OPEN_INLINE_SOLID_BYTES: usize = 64 * 1024;
/// The open meshes small solids itself up to this much ACIS data in all; the
/// rest follow off the UI thread. A drawing of a few small solids opens whole.
const OPEN_INLINE_SOLID_BUDGET: usize = 2 * 1024 * 1024;

/// What an open that leaves its heavy solids for later goes through before the
/// drawing shows: the ACIS data it meshes, in bytes, and the objects it draws.
/// A sheet draws them for itself and twice for each of its viewports.
#[cfg(not(target_arch = "wasm32"))]
pub fn open_work(doc: &Document) -> (usize, usize) {
    let sheet = crate::entities::drawing_vars::saved_active_layout(doc).and_then(|name| {
        doc.objects.values().find_map(|object| match object {
            document::objects::ObjectType::Layout(layout) if layout.name.eq_ignore_ascii_case(&name) => {
                Some(layout.block_record)
            }
            _ => None,
        })
    });
    let (mut bytes, mut objects, mut viewports) = (0, 0, 0);
    for entity in doc.entities() {
        objects += 1;
        bytes += deferrable_acis(entity).map(acis_bytes).filter(|&bytes| bytes <= OPEN_INLINE_SOLID_BYTES).unwrap_or(0);
        // The sheet's own viewport is one of them.
        viewports += usize::from(
            matches!(entity, EntityType::Viewport(_)) && Some(entity.common().owner_handle) == sheet,
        );
    }
    (bytes.min(OPEN_INLINE_SOLID_BUDGET), objects * (2 * viewports).saturating_sub(1).max(1))
}

/// Split the solids to mesh into those the open builds and those left to a
/// background job: the smallest are kept while they fit the budget. Both lists
/// come back largest first, so the slowest bodies start first and do not end a
/// parallel build alone.
fn split_open_meshes(doc: &Document, handles: Vec<Handle>, defer: bool) -> (Vec<Handle>, Vec<Handle>) {
    let sized: Vec<(Handle, Option<usize>)> = handles
        .into_iter()
        .map(|handle| {
            let acis = doc.get_entity(handle).and_then(deferrable_acis);
            (handle, acis.map(acis_bytes))
        })
        .collect();
    if !defer {
        return split_by_size(sized, usize::MAX, usize::MAX);
    }
    split_by_size(sized, OPEN_INLINE_SOLID_BYTES, OPEN_INLINE_SOLID_BUDGET)
}

/// [`split_open_meshes`] on the sizes: `None` is no ACIS solid, always built
/// at once; the smallest solids are kept while each is at most `each` bytes
/// and they total at most `budget`.
fn split_by_size(
    mut sized: Vec<(Handle, Option<usize>)>,
    each: usize,
    budget: usize,
) -> (Vec<Handle>, Vec<Handle>) {
    sized.sort_by_key(|&(_, bytes)| bytes.unwrap_or(0));
    let (mut inline, mut deferred) = (Vec::new(), Vec::new());
    let mut spent = 0usize;
    for (handle, bytes) in sized {
        match bytes {
            None => inline.push(handle),
            Some(bytes) if bytes <= each && spent.saturating_add(bytes) <= budget => {
                spent += bytes;
                inline.push(handle);
            }
            Some(_) => deferred.push(handle),
        }
    }
    inline.reverse();
    deferred.reverse();
    (inline, deferred)
}

/// One solid the open left to a background job, read off the scene so the job
/// needs no document.
pub struct DeferredMeshJob {
    pub handle: Handle,
    pub entity: EntityType,
    pub color: [f32; 4],
    pub key: u64,
    /// The scale its block is placed at where that is smaller than drawn,
    /// else one ([`crate::entities::solid3d::reduced_blocks`]).
    pub placed: f64,
    early: Option<EarlyBlockMesh>,
}

/// A solid in a block also contributes snaps to its references' wires. Give
/// one such solid a head start while the loader prepares the other geometry.
/// The first view never waits for it. If it is late, the usual background
/// job takes over the same work, including its stale-result checks.
#[derive(Debug, Clone)]
pub struct EarlyBlockMesh {
    handle: Handle,
    color: [f32; 4],
    receiver: Arc<std::sync::Mutex<std::sync::mpsc::Receiver<DeferredMesh>>>,
}

impl EarlyBlockMesh {
    fn start(job: DeferredMeshJob, settings: MeshBuildSettings) -> Option<Self> {
        let handle = job.handle;
        let color = job.color;
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("open-block-mesh".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                let _ = sender.send(build_deferred_mesh(&job, settings));
            })
            .ok()?;
        Some(Self {
            handle,
            color,
            receiver: Arc::new(std::sync::Mutex::new(receiver)),
        })
    }

    fn ready(&self) -> Option<DeferredMesh> {
        self.receiver.try_lock().ok()?.try_recv().ok()
    }
}

/// The display settings a solid's mesh is built at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshBuildSettings {
    pub facet_res: f64,
    pub chordal_deflection: Option<f64>,
    pub isolines: usize,
    pub edge_smooth: f32,
}

/// A deferred solid's mesh, as the background job built it.
pub struct DeferredMesh {
    pub handle: Handle,
    pub key: u64,
    pub settings: MeshBuildSettings,
    /// The job's [`DeferredMeshJob::placed`].
    pub placed: f64,
    pub mesh: Option<MeshLodSet>,
}

/// Build one deferred solid's mesh, off the UI thread. Only the kernel's
/// tessellation runs here; materials and the render frame are applied when the
/// scene installs it ([`Scene::install_deferred_meshes`]).
pub fn build_deferred_mesh(job: &DeferredMeshJob, settings: MeshBuildSettings) -> DeferredMesh {
    if let Some(early) = &job.early {
        if let Some(built) = early.receiver.lock().ok().and_then(|rx| rx.recv().ok()) {
            if built.handle == job.handle
                && built.key == job.key
                && built.settings == settings
                && built.placed == job.placed
                && early.color == job.color
            {
                return built;
            }
        }
    }
    let mesh = crate::scene::convert::solid3d_tess::tessellate_volume(
        &job.entity,
        job.color,
        settings.facet_res,
        settings.chordal_deflection.map(|chord| chord / job.placed),
        settings.isolines,
        settings.edge_smooth,
    );
    DeferredMesh {
        handle: job.handle,
        key: job.key,
        settings,
        placed: job.placed,
        mesh,
    }
}

impl Scene {
    /// The settings solids are meshed at now.
    pub fn mesh_build_settings(&self) -> MeshBuildSettings {
        let header = &self.session.document.header;
        let facet_res = header.facet_resolution;
        MeshBuildSettings {
            facet_res,
            chordal_deflection: crate::entities::solid3d::display_deflection(header, facet_res),
            isolines: crate::entities::solid3d::clamp_header_isolines(header.isolines),
            edge_smooth: self.display_settings.edge_smooth,
        }
    }

    /// Whether solids are still being meshed off the UI thread.
    pub fn has_pending_meshes(&self) -> bool {
        !self.models.pending_meshes.is_empty()
    }

    /// Whether the background job can mesh this object.
    pub(in crate::scene) fn solid_can_wait(&self, handle: Handle) -> bool {
        self.session
            .document
            .get_entity(handle)
            .and_then(deferrable_acis)
            .is_some()
    }

    /// Mesh the small ones of the pending solids among `handles` here, as an
    /// open does, and give back the rest for the background job.
    pub fn mesh_small_pending_solids(&mut self, handles: &[Handle]) -> Vec<Handle> {
        let pending = handles
            .iter()
            .copied()
            .filter(|handle| self.models.pending_meshes.contains(handle))
            .collect();
        let (now, later) = split_open_meshes(&self.session.document, pending, true);
        self.refresh_meshes_for_handles(&now);
        later
    }

    /// Mark the solids the open left unmeshed and read them for the background
    /// job, largest first.
    pub fn take_deferred_mesh_jobs(&mut self, handles: &[Handle]) -> Vec<DeferredMeshJob> {
        let mut jobs = Vec::with_capacity(handles.len());
        let reduced = crate::entities::solid3d::reduced_blocks(&self.session.document);
        for &handle in handles {
            let Some(entity) = self.session.document.get_entity(handle) else {
                continue;
            };
            let Some(acis) = deferrable_acis(entity) else {
                continue;
            };
            let key = crate::entities::solid3d::acis_data_key(acis);
            let color = self.render_style(entity).0;
            let early = self.models.early_block_mesh.take_if(|job| job.handle == handle);
            jobs.push(DeferredMeshJob {
                handle,
                entity: entity.clone(),
                color,
                key,
                placed: reduced.get(&entity.common().owner_handle).copied().unwrap_or(1.0),
                early,
            });
            self.models.pending_meshes.insert(handle);
        }
        jobs
    }

    /// Mesh every solid still waiting, here and now, largest first: for what
    /// reads every solid (a plot, an export, a script). A body the background
    /// job is lifting is waited for, not lifted again. Returns how many meshes
    /// went in.
    pub fn finish_pending_meshes(&mut self) -> usize {
        if self.models.pending_meshes.is_empty() {
            return 0;
        }
        let mut handles: Vec<Handle> = self.models.pending_meshes.iter().copied().collect();
        handles.sort_by_key(|&handle| {
            std::cmp::Reverse(
                self.session
                    .document
                    .get_entity(handle)
                    .and_then(deferrable_acis)
                    .map_or(0, acis_bytes),
            )
        });
        let jobs = self.take_deferred_mesh_jobs(&handles);
        let settings = self.mesh_build_settings();
        use crate::par::prelude::*;
        let built: Vec<DeferredMesh> = jobs
            .par_iter()
            .with_max_len(1)
            .map(|job| build_deferred_mesh(job, settings))
            .collect();
        let installed = self.install_deferred_meshes(built);
        // What is left names no solid any more.
        self.models.pending_meshes.clear();
        installed
    }

    /// Install meshes the background job built. A solid edited, erased or
    /// meshed again since is skipped; one built at settings changed since is
    /// meshed again here (its lift is kept, so only the tessellation repeats).
    /// Returns how many meshes went in.
    pub fn install_deferred_meshes(&mut self, built: Vec<DeferredMesh>) -> usize {
        if built.is_empty() {
            return 0;
        }
        let layout_blocks: std::collections::HashSet<Handle> = self
            .session
            .document
            .objects
            .values()
            .filter_map(|o| match o {
                document::objects::ObjectType::Layout(l) if !l.block_record.is_null() => {
                    Some(l.block_record)
                }
                _ => None,
            })
            .collect();
        let now = self.mesh_build_settings();
        let base_dir = self.models.material_base_dir.clone();
        let mut installed = Vec::new();
        let mut block_owners = HashSet::default();
        for item in built {
            if !self.models.pending_meshes.remove(&item.handle) {
                continue;
            }
            let Some(entity) = self.session.document.get_entity(item.handle) else {
                continue;
            };
            let Some(acis) = deferrable_acis(entity) else {
                continue;
            };
            if crate::entities::solid3d::acis_data_key(acis) != item.key {
                continue;
            }
            let color = self.render_style(entity).0;
            let mesh = if item.settings == now {
                item.mesh
            } else {
                crate::scene::convert::solid3d_tess::tessellate_volume(
                    entity,
                    color,
                    now.facet_res,
                    now.chordal_deflection.map(|chord| chord / item.placed),
                    now.isolines,
                    now.edge_smooth,
                )
            };
            let Some(mut mesh) = mesh else {
                continue;
            };
            let ([x0, y0, x1, y1], [z0, z1]) = (mesh.world_aabb, mesh.z_aabb);
            crate::entities::bounds::remember_acis_box(
                acis,
                [x0 as f64, y0 as f64, z0 as f64],
                [x1 as f64, y1 as f64, z1 as f64],
            );
            let doc = &self.session.document;
            let material = crate::scene::model::material_model::resolve_material_with_base(
                doc,
                entity,
                color,
                None,
                base_dir.as_deref(),
            );
            material.apply_to_with_face_overrides(&mut mesh, doc, base_dir.as_deref());
            crate::scene::model::visual_style_model::apply_mesh_visual_style(&mut mesh, doc, entity);
            if layout_blocks.contains(&entity.common().owner_handle) {
                self.models.meshes.insert(item.handle, offset_mesh_lod_set(mesh));
            } else {
                mesh.prepare_instance_source(item.handle);
                self.models.block_meshes.insert(item.handle, mesh);
                block_owners.insert(entity.common().owner_handle);
            }
            installed.push((item.handle, ChangeKind::Modified));
        }
        let count = installed.len();
        if count > 0 {
            self.show_arrived(|scene| scene.redraw_arrived_meshes(installed, block_owners));
        }
        count
    }

    /// Redraws with what came in from the background (meshes, the points of a
    /// cloud): `redraw` raises the geometry epoch, the drawing is the same.
    pub fn show_arrived(&mut self, redraw: impl FnOnce(&mut Self)) {
        let drawing = self.drawing_epoch();
        redraw(self);
        self.epochs.shown_of = Some((self.epochs.geometry_epoch, drawing));
    }

    /// The epoch of the last change to the drawing itself or to a record in it
    /// ([`Epochs::document_epoch`]), past what only came in since
    /// ([`Scene::show_arrived`]). A save compares this to tell whether it
    /// wrote what stands.
    pub fn drawing_epoch(&self) -> u64 {
        let drawn = match self.epochs.shown_of {
            Some((shown, drawing)) if shown == self.epochs.geometry_epoch => drawing,
            _ => self.epochs.geometry_epoch,
        };
        drawn.max(self.epochs.record_epoch)
    }
}

pub fn build_derived_caches_impl(
    doc: &Document,
    progress: Option<&(dyn Fn(u16) + Sync)>,
    material_base_dir: Option<&std::path::Path>,
    defer_heavy_solids: bool,
) -> DerivedCaches {
    // A new drawing must not inherit the previous one's resolved images — drop
    // the memoised set so each reference re-reads / re-fetches once here (and
    // stays cached across this document's later cache rebuilds).
    crate::scene::model::image_model::clear_image_cache();
    let object_data = crate::entities::object_data::build_cache(doc);
    // model-space block handle (same logic as Scene::model_space_block_handle)
    let model_block = doc
        .objects
        .values()
        .find_map(|obj| {
            if let document::objects::ObjectType::Layout(l) = obj {
                if l.name == "Model" && !l.block_record.is_null() {
                    Some(l.block_record)
                } else {
                    None
                }
            } else {
                None
            }
        })
        .unwrap_or_else(|| {
            doc.block_records
                .get("*Model_Space")
                .map(|br| br.handle)
                .unwrap_or(Handle::NULL)
        });

    // world_offset selection
    //
    // Header `$EXTMIN`/`$EXTMAX` is the fast path, but it's untrustworthy:
    // the sentinel (1e20 / -1e20) when the writer never computed extents,
    // stale values when a drawing was edited and extents weren't refreshed,
    // and top-level extents that span only an Insert's bounding box rather
    // than the actual MSPACE geometry. Any of those
    // leave the precision-preserving offset wrong, so direct MSPACE
    // entities render at huge magnitudes and f32 wires lose precision.
    //
    // Cross-check the header against a per-entity AABB scan of MSPACE
    // (same `bounding_box()` API and same SANE_EXTENT/zero-placeholder
    // filters that `cache::block_cache::build_defn` already uses for block defns)
    // and prefer the entity-scan when the header center drifts more than
    // 10× its own half-span away from the entity centroid.
    use crate::par::prelude::*;

    // Single pass over entities does triple duty: classify cache-kind handle
    // lists (hatch / image / mesh) AND accumulate per-entity centroids for the
    // world_offset median. Folding the offset scan in here collapses what were
    // two O(N) `entities()` walks (offset scan + handle collection) into one.
    // Heavy tessellation runs in parallel below, reading entities via
    // `doc.get_entity(h)` (O(1) HashMap lookup); no clones in this pass.
    let prep = offset_prep(doc, model_block);
    let mut hatch_handles: Vec<Handle> = Vec::new();
    let mut image_handles: Vec<Handle> = Vec::new();
    let mut mesh_handles: Vec<Handle> = Vec::new();
    let mut centers: Vec<[f64; 3]> = Vec::new();
    //
    // The per-entity `bounding_box()` behind the centroid is the expensive
    // part, so the scan itself runs in parallel; the order-preserving collect
    // keeps the handle lists and centroids in document order, and the cheap
    // gather below stays serial.
    #[derive(Clone, Copy)]
    enum CacheKind {
        None,
        Hatch,
        Image,
        Mesh,
    }
    let entity_refs: Vec<&EntityType> = doc.entities().collect();
    let entity_total = entity_refs.len().max(1);
    let scanned_count = std::sync::atomic::AtomicUsize::new(0);
    let scanned: Vec<(CacheKind, Option<[f64; 3]>)> = entity_refs
        .par_iter()
        .map(|&e| {
            let kind = match e {
                EntityType::Hatch(_) | EntityType::Solid(_) => CacheKind::Hatch,
                EntityType::RasterImage(_) | EntityType::Ole2Frame(_) | EntityType::Underlay(_) => {
                    CacheKind::Image
                }
                EntityType::Solid3D(_)
                | EntityType::Region(_)
                | EntityType::Body(_)
                | EntityType::Surface(_)
                | EntityType::Mesh(_)
                | EntityType::PolygonMesh(_)
                | EntityType::PolyfaceMesh(_) => CacheKind::Mesh,
                _ => CacheKind::None,
            };
            let centroid = offset_centroid(e, model_block, &prep);
            let done = scanned_count.fetch_add(1, Ordering::Relaxed) + 1;
            if done & 0x1fff == 0 {
                if let Some(progress) = progress {
                    progress(((done as u64 * 4000) / entity_total as u64) as u16);
                }
            }
            (kind, centroid)
        })
        .collect();
    for (e, (kind, centroid)) in entity_refs.iter().zip(scanned) {
        let h = e.common().handle;
        match kind {
            CacheKind::Hatch => hatch_handles.push(h),
            CacheKind::Image => image_handles.push(h),
            CacheKind::Mesh => mesh_handles.push(h),
            CacheKind::None => {}
        }
        if let Some(c) = centroid {
            centers.push(c);
        }
    }
    drop(entity_refs);
    if let Some(progress) = progress {
        progress(4000);
    }
    let (local_center, local_extent_max) = cluster_extent_from_centers(centers, &doc.header);
    let (mesh_handles, mut deferred_meshes) = split_open_meshes(doc, mesh_handles, defer_heavy_solids);
    for &handle in &deferred_meshes {
        if let Some(acis) = doc.get_entity(handle).and_then(deferrable_acis) {
            crate::entities::bounds::defer_acis_box(acis);
        }
    }

    // Default bg adaptation target at load: the model background (paper
    // bg is only relevant after the user enters a paper layout, and
    // `synced_hatch_models` re-runs `render_style` per-frame anyway so
    // the per-layout adaptation kicks in later regardless).
    const LOAD_BG: [f32; 4] = [33.0 / 255.0, 40.0 / 255.0, 48.0 / 255.0, 1.0];

    // FACETRES biases one shared chordal tolerance for all solids.
    // Top-level (layout-owned) solids are offset into the render frame; block
    // definition solids keep block-local coords for per-INSERT instancing. (#123)
    let facet_res = doc.header.facet_resolution;
    let chordal_deflection = crate::entities::solid3d::display_deflection(&doc.header, facet_res);
    // A solid in a block placed smaller than drawn is meshed that much coarser.
    let reduced = crate::entities::solid3d::reduced_blocks(doc);
    let isolines = crate::entities::solid3d::clamp_header_isolines(doc.header.isolines);
    // Real layout blocks come from the Layout objects' block_record handles —
    // `BlockRecord::is_layout()` is unreliable here (it flags ordinary blocks).
    let layout_blocks: std::collections::HashSet<Handle> = doc
        .objects
        .values()
        .filter_map(|o| match o {
            document::objects::ObjectType::Layout(l) if !l.block_record.is_null() => {
                Some(l.block_record)
            }
            _ => None,
        })
        .collect();
    // Leave the inline byte budget alone. Only a block solid can force a
    // large reference to expand again for its snap points. Start at most
    // one per open and let the normal queue handle all of the others.
    let mut early_block_mesh = if cfg!(target_arch = "wasm32") {
        None
    } else {
        let job = deferred_meshes.iter().find_map(|&handle| {
            let entity = doc.get_entity(handle)?;
            let owner = entity.common().owner_handle;
            if owner.is_null() || layout_blocks.contains(&owner) {
                return None;
            }
            let key = crate::entities::solid3d::acis_data_key(deferrable_acis(entity)?);
            let (raw, ..) = view::render::render_style_for(doc, entity);
            Some(DeferredMeshJob {
                handle,
                entity: entity.clone(),
                color: view::render::adapt_to_bg(raw, LOAD_BG),
                key,
                placed: reduced.get(&owner).copied().unwrap_or(1.0),
                early: None,
            })
        });
        let settings = MeshBuildSettings {
            facet_res,
            chordal_deflection,
            isolines,
            edge_smooth: crate::entities::mesh::DEFAULT_EDGE_SMOOTH,
        };
        job.and_then(|job| EarlyBlockMesh::start(job, settings))
    };

    let detail_total = hatch_handles
        .len()
        .saturating_add(image_handles.len())
        .saturating_add(mesh_handles.len())
        .max(1);
    let detail_done = std::sync::atomic::AtomicUsize::new(0);
    let report_detail = |done: usize| {
        if let Some(progress) = progress {
            let value = 4000u64 + done as u64 * 6000 / detail_total as u64;
            progress(value.min(10000) as u16);
        }
    };

    // hatches
    let hatches: HashMap<Handle, HatchModel> = hatch_handles
        .par_iter()
        .filter_map(|&handle| {
            let source = doc.get_entity(handle)?;
            let contextual = annotative::entity_for_annotation_context(
                doc,
                source,
                annotative::scale_handle_by_name(doc, &doc.header.current_annotation_scale),
            );
            let e = contextual.as_ref();
            let (raw, ..) = view::render::render_style_for(doc, e);
            let color = view::render::adapt_to_bg(raw, LOAD_BG);
            let model = match e {
                EntityType::Hatch(dxf) => Scene::hatch_model_from_dxf(dxf, color),
                EntityType::Solid(solid) => Some(Scene::solid_hatch_model(solid, color)),
                _ => None,
            };
            let result = model.map(|m| (handle, m));
            let done = detail_done.fetch_add(1, Ordering::Relaxed) + 1;
            if done & 0xff == 0 || done == detail_total {
                report_detail(done);
            }
            result
        })
        .collect();

    // images
    let images: HashMap<Handle, ImageModel> = image_handles
        .par_iter()
        .filter_map(|&handle| {
            let result = match doc.get_entity(handle)? {
                EntityType::RasterImage(img) => {
                    ImageModel::from_raster_image(img).map(|m| (handle, m))
                }
                EntityType::Ole2Frame(ole) => ImageModel::from_ole2frame(ole).map(|m| (handle, m)),
                EntityType::Underlay(u) => match doc.objects.get(&u.definition_handle) {
                    Some(document::objects::ObjectType::UnderlayDefinition(def)) => {
                        // Paper-space underlays adjust to the white sheet.
                        let owner = u.common.owner_handle;
                        let background = if owner.is_null() || owner == model_block {
                            LOAD_BG
                        } else {
                            [1.0, 1.0, 1.0, 1.0]
                        };
                        ImageModel::from_underlay(u, def, background, None).map(|m| (handle, m))
                    }
                    _ => None,
                },
                _ => None,
            };
            let done = detail_done.fetch_add(1, Ordering::Relaxed) + 1;
            if done & 0xff == 0 || done == detail_total {
                report_detail(done);
            }
            result
        })
        .collect();

    let build_mesh = |handle: Handle, ready: Option<MeshLodSet>| {
        let e = doc.get_entity(handle)?;
        let (raw, ..) = view::render::render_style_for(doc, e);
        let color = view::render::adapt_to_bg(raw, LOAD_BG);
        let material = crate::scene::model::material_model::resolve_material_with_base(
            doc,
            e,
            color,
            None,
            material_base_dir,
        );
        let top_level = layout_blocks.contains(&e.common().owner_handle);
        let mesh = ready.or_else(|| {
            crate::scene::convert::solid3d_tess::tessellate_volume(
                e,
                color,
                facet_res,
                crate::entities::solid3d::placed_deflection(
                    chordal_deflection,
                    &reduced,
                    e.common().owner_handle,
                ),
                isolines,
                // The open builds at the default angle; the scene that takes
                // these meshes rebuilds them at another (`Scene::set_edge_smooth`).
                crate::entities::mesh::DEFAULT_EDGE_SMOOTH,
            )
        });
        mesh.map(|mut mesh| {
            // The mesh's box is the solid's extents: kept, the extents and the
            // entity index need no B-rep read of their own.
            if let Some(acis) = deferrable_acis(e) {
                let ([x0, y0, x1, y1], [z0, z1]) = (mesh.world_aabb, mesh.z_aabb);
                crate::entities::bounds::remember_acis_box(
                    acis,
                    [x0 as f64, y0 as f64, z0 as f64],
                    [x1 as f64, y1 as f64, z1 as f64],
                );
            }
            material.apply_to_with_face_overrides(&mut mesh, doc, material_base_dir);
            crate::scene::model::visual_style_model::apply_mesh_visual_style(&mut mesh, doc, e);
            let mesh = if top_level {
                offset_mesh_lod_set(mesh)
            } else {
                mesh
            };
            (handle, mesh, top_level)
        })
    };
    // Largest first, one solid per task: the slowest bodies start at once.
    let mut built: Vec<(Handle, MeshLodSet, bool)> = mesh_handles
        .par_iter()
        .with_max_len(1)
        .filter_map(|&handle| {
            let result = build_mesh(handle, None);
            let done = detail_done.fetch_add(1, Ordering::Relaxed) + 1;
            if done & 0xff == 0 || done == detail_total {
                report_detail(done);
            }
            result
        })
        .collect();
    // Incorporate a ready result before constructing the first block cache.
    // The document has stayed immutable since this job was created.
    if let Some(ready) = early_block_mesh.as_ref().and_then(EarlyBlockMesh::ready) {
        early_block_mesh = None;
        if let Some(mesh) = ready.mesh.and_then(|m| build_mesh(ready.handle, Some(m))) {
            deferred_meshes.retain(|&h| h != ready.handle);
            built.push(mesh);
            crate::perf_record!("[perf] open-block-mesh ready before first wire build");
        }
    }
    let mut meshes: HashMap<Handle, MeshLodSet> = HashMap::default();
    let mut block_meshes: HashMap<Handle, MeshLodSet> = HashMap::default();
    for (handle, mut m, top_level) in built {
        if top_level {
            meshes.insert(handle, m);
        } else {
            m.prepare_instance_source(handle);
            block_meshes.insert(handle, m);
        }
    }

    if let Some(progress) = progress {
        progress(10000);
    }

    DerivedCaches {
        read_stats: None,
        source_sha256: None,
        local_extent_max,
        local_center,
        hatches,
        images,
        meshes,
        block_meshes,
        deferred_meshes,
        early_block_mesh,
        object_data,
        xrefs: Vec::new(),
        prepared_geometry: None,
        timings: OpenTimings::default(),
    }
}

/// Prepare the expensive first Model wire set and spatial interaction index on
/// the loader thread. The temporary `Scene` never crosses threads (it contains
/// `Rc`/`RefCell` state); only its Send-safe document and immutable prepared
/// geometry are returned.
#[cfg(not(target_arch = "wasm32"))]
pub fn prepare_open_geometry(
    doc: Document,
    caches: &mut DerivedCaches,
    model_bg: [f32; 4],
) -> (Document, PreparedOpenGeometry) {
    prepare_open_geometry_with_sheet(doc, caches, model_bg, None, None)
}

/// Also prepares the saved paper layout when the drawing opens on one.
#[cfg(not(target_arch = "wasm32"))]
pub fn prepare_open_geometry_with_sheet(
    doc: Document,
    caches: &mut DerivedCaches,
    model_bg: [f32; 4],
    paper_bg: Option<[f32; 4]>,
    progress: Option<OpenGeometryProgress>,
) -> (Document, PreparedOpenGeometry) {
    let mut scene = Scene::new();
    scene.session.document = doc;
    // The UI repairs the catalog linetypes of an opened drawing; repaired
    // here first, everything built below (the model, the sheets) is built
    // from the drawing the UI keeps, and the UI's pass finds nothing to do.
    // Built before it, a sheet's sets keyed on complex linetypes the drawing
    // did not have yet and were never found.
    crate::catalog::linetypes::repair_document(&mut scene.session.document);
    // Resolve style fonts on the loader so Properties need not read them on
    // its first refresh. Use this scene for the dependency index below.
    for style in scene.session.document.text_styles.iter() {
        let _ = crate::entities::text_support::resolve_text_style(&style.name, &scene.session.document);
    }
    // Solid meshes give solid wires their corner snaps; lent to the scene
    // for the build and handed back below.
    scene.models.meshes = std::mem::take(&mut caches.meshes);
    scene.models.block_meshes = std::mem::take(&mut caches.block_meshes);
    scene.models.pending_meshes = caches.deferred_meshes.iter().copied().collect();
    scene.display_settings.local_extent_max = caches.local_extent_max;
    scene.display_settings.local_center = caches.local_center;
    scene.view_state.bg_color = model_bg;
    scene.sync_annotation_scale_from_header();
    scene.session.current_layout = "Model".to_string();
    let camera = scene.view_state.camera.borrow().clone();
    let perf = crate::perf::enabled();
    let t_wires = perf.then(iced::time::Instant::now);
    let saved_model = crate::entities::drawing_vars::saved_active_layout(&scene.session.document)
        .map_or(scene.session.document.header.show_model_space, |name| {
            name.eq_ignore_ascii_case("Model")
        });
    // Prepare only the layout used on the first frame. Other layouts build
    // on demand and do not keep a second document alive after opening.
    let sheet_ready = paper_bg
        .filter(|_| !saved_model && !Scene::low_memory_viewing())
        .and_then(|paper_bg| {
            let names = scene.layout_names();
            let sheet = crate::entities::drawing_vars::saved_active_layout(&scene.session.document)
                .and_then(|name| names.iter().skip(1).find(|known| known.eq_ignore_ascii_case(&name)))
                .or_else(|| names.get(1))?
                .clone();
            let job = SheetPrewarmJob {
                document: scene.session.document.clone(),
                hatches: caches.hatches.clone(),
                meshes: scene.models.meshes.clone(),
                block_meshes: scene.models.block_meshes.clone(),
                pending_meshes: scene.models.pending_meshes.clone(),
                local_extent_max: caches.local_extent_max,
                local_center: caches.local_center,
                model_bg,
                paper_bg,
                sheet,
                progress: progress.clone(),
            };
            Some(Box::new(job.run()))
        });
    let model_ready = saved_model && !Scene::low_memory_viewing();
    let wires = if model_ready {
        *scene.tessellation.open_progress.borrow_mut() = progress.clone();
        scene.model_tile_wires_arc(0, &camera, 1.0, 1.0)
    } else {
        WireSet::default()
    };
    // A sheet has reported to the end by now; the model has its indexes left.
    let progress = progress.filter(|_| model_ready);
    if let Some(progress) = &progress {
        progress(700);
    }
    let wires_ms = crate::perf::elapsed_ms(t_wires);
    // The temporary scene is discarded after this function. Keep its spatial
    // entity index so opening a large drawing does not rebuild the same O(N)
    // index synchronously on the UI thread during the 99.5% finalization step.
    let t_entity_index = perf.then(iced::time::Instant::now);
    let _ = scene.entity_index();
    let entity_index =
        std::mem::take(&mut *scene.caches.entity_index_cache.borrow_mut()).map(|(_, index)| index);
    let entity_index_ms = crate::perf::elapsed_ms(t_entity_index);
    if let Some(progress) = &progress {
        progress(800);
    }
    // Build detailed picking indexes only for sources the user interacts with.
    if perf {
        crate::perf_record!(
            "[perf] open-finalize wires={:.1}ms entity_index={:.1}ms wire_models={}",
            wires_ms,
            entity_index_ms,
            wires.len(),
        );
    }
    // Taken, not cloned: the scene is discarded on the next line.
    let tess_memo = std::mem::take(&mut *scene.tessellation.resident_tess_memo.borrow_mut());
    let tess_memo_backing = std::mem::take(&mut *scene.tessellation.resident_memo_backing.borrow_mut());
    let tess_guard = scene.tessellation.resident_tess_guard.get();
    let tess_guard_parts = scene.tessellation.resident_tess_guard_parts.get();
    let tess_atlas = scene.tessellation.resident_tess_atlas.get();
    let tess_complex_lt = scene.tessellation.resident_tess_complex_lt.get();
    let draw_depths = scene.caches.draw_depth_cache.borrow_mut().take();
    // The layout the loader already built for exactly these wires. Taken by
    // identity so it cannot be paired with a different assembly.
    let resident_layout = scene
        .tessellation.resident_wire_sets
        .borrow_mut()
        .drain()
        .find_map(|(_, set)| {
            Arc::ptr_eq(&set.wires, &wires.wires)
                .then_some(set.layout)
                .flatten()
        });
    let block_defns: Vec<(u64, Arc<cache::block_cache::BlockCache>)> =
        std::mem::take(&mut *scene.caches.block_defn_cache.borrow_mut())
            .into_iter()
            .map(|(key, (_epoch, cache))| (key, cache))
            .collect();
    // Reuse the index if first-view preparation already built it.
    let dependency_index = scene
        .caches.dependency_index_cache
        .get_mut()
        .take()
        .unwrap_or_else(|| Arc::new(scene.rebuild_dependency_index()));
    let doc = std::mem::replace(&mut scene.session.document, Document::new());
    caches.meshes = std::mem::take(&mut scene.models.meshes);
    caches.block_meshes = std::mem::take(&mut scene.models.block_meshes);
    (
        doc,
        PreparedOpenGeometry {
            dependency_index: Some(dependency_index),
            wires,
            interaction_index: None,
            entity_index,
            tess_memo,
            tess_memo_backing,
            tess_guard,
            tess_guard_parts,
            tess_atlas,
            block_defns,
            draw_depths,
            resident_layout,
            handle_index: None,
            insert_hatches: None,
            tess_complex_lt,
            sheet_ready,
        },
    )
}

/// Mirrors `cache::block_cache::SANE_EXTENT` — wire coords past this magnitude
/// are treated as corruption rather than precision-relevant geometry.
const CLUSTER_SANE_EXTENT: f64 = 1.0e8;

/// MSPACE-membership prep shared by the world-offset centroid scan.
///
/// The filter here MUST agree with `belongs_to_visible_block` (the
/// render-time filter): if rendering treats an entity as MSPACE but we skip
/// it here, our offset misses on-screen geometry and direct WCS-coordinate
/// wires drag f32 precision to its knees. Conversely, including block-defn
/// entities the render path drops would pull the centroid toward block-local
/// origins.
struct OffsetPrep {
    /// `Some` when the model BlockRecord enumerates its entities; the offset
    /// scan uses this set directly. `None` falls back to the legacy
    /// permissive owner-based interpretation.
    mspace_set: Option<rustc_hash::FxHashSet<Handle>>,
    any_enumerated: bool,
    owned_by_other_block: rustc_hash::FxHashSet<Handle>,
}

fn offset_prep(doc: &document::Document, model_block: Handle) -> OffsetPrep {
    let model_br = doc.block_records.iter().find(|br| br.handle == model_block);
    let mspace_set: Option<rustc_hash::FxHashSet<Handle>> = model_br
        .filter(|br| !br.entity_handles.is_empty())
        .map(|br| br.entity_handles.iter().copied().collect());
    let any_enumerated = doc
        .block_records
        .iter()
        .any(|br| !br.entity_handles.is_empty());
    let owned_by_other_block: rustc_hash::FxHashSet<Handle> = if mspace_set.is_none() {
        doc.block_records
            .iter()
            .filter(|br| br.handle != model_block)
            .flat_map(|br| br.entity_handles.iter().copied())
            .collect()
    } else {
        rustc_hash::FxHashSet::default()
    };
    OffsetPrep {
        mspace_set,
        any_enumerated,
        owned_by_other_block,
    }
}

/// Per-entity centroid for the world-offset scan, or `None` if the entity is
/// not MSPACE geometry / has no usable bbox. Single-outlier-robust because
/// the caller takes the median of these per-entity centroids rather than a
/// global min/max midpoint.
fn offset_centroid(e: &EntityType, model_block: Handle, prep: &OffsetPrep) -> Option<[f64; 3]> {
    let c = e.common();
    let h = c.handle;
    let include = if let Some(ref set) = prep.mspace_set {
        set.contains(&h)
    } else if c.owner_handle == model_block {
        true
    } else if !c.owner_handle.is_null() {
        false
    } else if prep.owned_by_other_block.contains(&h) {
        false
    } else {
        // owner null + h not enumerated by any block: legacy permissive
        // when no block enumerated at all, strict drop otherwise (same
        // as belongs_to_visible_block).
        !prep.any_enumerated
    };
    if !include {
        return None;
    }
    // Skip block-defn sentinels and AttributeDefinition — same as
    // cache::block_cache::build_defn. Their bboxes don't represent drawable
    // MSPACE geometry.
    if matches!(
        e,
        EntityType::Block(_) | EntityType::BlockEnd(_) | EntityType::AttributeDefinition(_)
    ) {
        return None;
    }
    let (bmin, bmax) = match e {
        EntityType::Insert(ins) => (ins.insert_point, ins.insert_point),
        _ => {
            let bb = e.as_entity().bounding_box();
            (bb.min, bb.max)
        }
    };
    // Empty-entity placeholder (Polyline/Hatch/Spline/Mesh with no
    // vertices). Including these would pull the centroid toward origin
    // and destroy precision on UTM-authored content.
    if bmin.x == 0.0
        && bmin.y == 0.0
        && bmin.z == 0.0
        && bmax.x == 0.0
        && bmax.y == 0.0
        && bmax.z == 0.0
    {
        return None;
    }
    let cx = (bmin.x + bmax.x) * 0.5;
    let cy = (bmin.y + bmax.y) * 0.5;
    let cz = (bmin.z + bmax.z) * 0.5;
    if !cx.is_finite() || !cy.is_finite() || !cz.is_finite() {
        return None;
    }
    if cx.abs() > CLUSTER_SANE_EXTENT || cy.abs() > CLUSTER_SANE_EXTENT {
        return None;
    }
    Some([cx, cy, cz])
}

/// Pick the model-space precision-preserving offset and the `fit_all`
/// outlier-rejection limit from the collected per-entity `centers`.
///
/// Prefers the entity-centroid median; cross-checks against header
/// `$EXTMIN/$EXTMAX` only as a fallback when the entity scan found nothing.
/// `centers` is gathered by the caller's single entity walk (see
/// [`build_derived_caches`]) so no separate AABB pass is needed.
/// Returns `(center, half_span)` of the dense entity cluster. The center is the
/// median of entity centroids — robust against a second, far cluster (e.g. a
/// small-coordinate legend beside a UTM survey), unlike the raw extents centre
/// which would land in the empty gap between them.
fn cluster_extent_from_centers(
    centers: Vec<[f64; 3]>,
    header: &document::document::HeaderVariables,
) -> ([f64; 2], f32) {
    const SANE_EXTENT: f64 = CLUSTER_SANE_EXTENT;
    let entity_ok = !centers.is_empty();

    // 95th-percentile distance from the median × 2 gives the half-span of the
    // dense cluster while leaving room for legitimate outliers (sparse leaders,
    // dimensions, scattered annotations).
    let median = |v: &mut Vec<f64>| -> f64 {
        v.sort_by(|a, b| a.total_cmp(b));
        v[v.len() / 2]
    };
    let percentile = |v: &mut Vec<f64>, frac: f64| -> f64 {
        v.sort_by(|a, b| a.total_cmp(b));
        let i = ((v.len() as f64 - 1.0) * frac).round() as usize;
        v[i]
    };
    let (ecenter, espan_max) = if entity_ok {
        let mut xs: Vec<f64> = centers.iter().map(|c| c[0]).collect();
        let mut ys: Vec<f64> = centers.iter().map(|c| c[1]).collect();
        let mx = median(&mut xs);
        let my = median(&mut ys);
        let mut dx: Vec<f64> = centers.iter().map(|c| (c[0] - mx).abs()).collect();
        let mut dy: Vec<f64> = centers.iter().map(|c| (c[1] - my).abs()).collect();
        let p95 = percentile(&mut dx, 0.95).max(percentile(&mut dy, 0.95));
        ([mx, my], (p95 * 2.0).max(1.0) as f32)
    } else {
        ([0.0, 0.0], 0.0)
    };

    // ── Header extents (fallback only) ───────────────────────────────────
    let hmin = header.model_space_extents_min;
    let hmax = header.model_space_extents_max;
    let header_ok = hmin.x < hmax.x
        && hmin.y < hmax.y
        && hmin.x.abs() < SANE_EXTENT
        && hmax.x.abs() < SANE_EXTENT
        && hmin.y.abs() < SANE_EXTENT
        && hmax.y.abs() < SANE_EXTENT;

    // Geometry reaches the GPU as absolute coordinates (the double-single
    // relative-to-eye path keeps it precise at UTM scale), so only the
    // cluster span — for camera fit and cull — is derived from the content.
    if entity_ok {
        (ecenter, espan_max)
    } else if header_ok {
        let hw = ((hmax.x - hmin.x) * 0.5) as f32;
        let hh = ((hmax.y - hmin.y) * 0.5) as f32;
        let hz = ((hmax.z - hmin.z) * 0.5).max(1.0) as f32;
        let hcenter = [(hmin.x + hmax.x) * 0.5, (hmin.y + hmax.y) * 0.5];
        (hcenter, hw.max(hh).max(hz) * 10.0)
    } else {
        ([0.0, 0.0], 1e9_f32)
    }
}

/// One viewport to render this frame — a camera, the screen rectangle it
/// occupies, and the render mode it draws with. The unified renderer
/// produces a `Vec<ViewportInstance>` for both layouts: a Model layout is
/// one full-canvas instance (or several tiled ones), a paper layout is one
/// instance per floating content viewport. The pipeline draws each in its
/// own scissor pass, so a single shader widget covers every case.
#[derive(Clone)]
pub struct ViewportInstance {
    /// Source viewport entity handle, or `Handle::NULL` for the implicit
    /// full-canvas Model view that has no backing entity yet.
    pub handle: Handle,
    /// Source Model-space tile index, or `None` for paper-layout viewports
    /// (they're identified by `handle` instead). Used as the cache key for
    /// `Scene::model_tile_wires_arc` so each pane reuses its own entry on
    /// camera moves instead of accumulating one per camera hash.
    pub tile_idx: Option<usize>,
    /// Screen rectangle (pixels, canvas-relative) this viewport fills.
    pub screen_rect: iced::Rectangle,
    pub camera: Camera,
    pub render_mode: document::entities::ViewportRenderMode,
    /// `true` when this is the viewport receiving cursor input.
    pub active: bool,
    /// `true` when this view's grid is switched on — drives `grid_views`, so the
    /// grid overlay enumerates the exact same sub-views (tile or floating
    /// viewport) the renderer does, instead of a parallel copy.
    pub grid_on: bool,
    /// This view's own snap and grid spacing, so each view draws its grid.
    pub spacing: ViewSpacing,
    /// `true` for the full-canvas paper "sheet" viewport — the layout's own
    /// view (paper-space entities, top-locked), the paper equivalent of the
    /// Model view. Floating content viewports overlay it.
    pub paper_sheet: bool,
    /// `true` for the second sheet pass, drawn after the content viewports:
    /// the paper-space entities that come after the first content viewport
    /// in draw order, so they cover what the viewports show.
    pub sheet_over: bool,
}

/// One pane of the Model-space tiled viewport layout: the normalized screen
/// rectangle it fills and the camera it last had. The active tile uses the
/// live `Scene::camera` (so orbit/pan/zoom drive it); inactive tiles keep a
/// snapshot here, swapped in when they become active.
#[derive(Clone)]
pub struct ModelTile {
    pub rect: iced::Rectangle,
    pub camera: Camera,
    /// Visual style for this tile alone — each pane carries its own so
    /// changing one tile's render mode never touches the others.
    pub render_mode: document::entities::ViewportRenderMode,
    /// Grid display + grid-snap for this viewport alone, round-tripped through
    /// its VPort entry. The app mirrors the *active* tile's pair into the live
    /// grid/snap toggles. (#121)
    pub grid_on: bool,
    pub snap_on: bool,
    /// Snap and grid spacing for this viewport alone, in the same VPort entry.
    pub spacing: ViewSpacing,
    /// The 2D lock of this viewport alone. The file does not store it.
    pub plan_lock: PlanLock,
    /// The point clouds this viewport does not show. The file does not store
    /// them.
    pub hidden_clouds: hidden_clouds::HiddenClouds,
    /// How this viewport shows its point clouds while they are aligned. The
    /// file does not store it.
    pub cloud_look: Arc<cloud_look::CloudLook>,
    pub geo_map: live_map::GeoMapMode,
}

/// The 2D lock (PLANLOCK) of one Model pane. The app applies it.
#[derive(Clone, Default)]
pub struct PlanLock {
    /// `None` until the app gives the pane its start state.
    pub on: Option<bool>,
    /// The last view seen on the drafting plane: put back when a command
    /// tilts it.
    pub plan_view: Option<Camera>,
    /// "Allow once": the view may leave the plane until it is back on it.
    pub allowed: bool,
    /// The camera generation the lock last checked.
    pub seen: u64,
}

/// Gap (pixels) between Model panes — the `pane_grid` spacing and the visible
/// divider width. The renderer derives tile rects through this same spacing so
/// the drawn viewports line up exactly with the pane_grid layout.
pub const TILE_DIVIDER_PX: f32 = 2.0;
/// Extra grab width around a Model-pane divider where its resize arrows
/// show (split across both sides).
pub const TILE_RESIZE_LEEWAY_PX: f32 = 6.0;

/// Minimum used until the viewport render-mode bar reports its natural width.
pub const MODEL_PANE_MIN_FALLBACK_PX: f32 = 50.0;

/// Shift every vertex of a freshly tessellated `MeshLodSet` into the
/// scene's local f32 space by subtracting `world_offset`. ACIS / SAT
/// tessellation hands us WCS coordinates; the wire / hatch / face3d
/// paths run in `(WCS - world_offset)` so meshes at large UTM-scale
/// origins would otherwise float far away from the rest of the
/// geometry. Also recomputes `world_aabb` so per-frame LOD / cull math
/// uses the same space.
fn offset_mesh_lod_set(mut set: MeshLodSet) -> MeshLodSet {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for lod in &mut set.lods {
        // Reconstruct the f64 absolute position from the double-single pair,
        // subtract world_offset in f64, then re-split into (high, low) so the
        // relative-to-eye shader keeps sub-unit precision at UTM scale.
        let has_low = lod.verts_low.len() == lod.verts.len();
        if !has_low {
            lod.verts_low = vec![[0.0; 3]; lod.verts.len()];
        }
        for (v, vl) in lod.verts.iter_mut().zip(lod.verts_low.iter_mut()) {
            let ax = v[0] as f64 + vl[0] as f64;
            let ay = v[1] as f64 + vl[1] as f64;
            let az = v[2] as f64 + vl[2] as f64;
            let hx = ax as f32;
            let hy = ay as f32;
            let hz = az as f32;
            *v = [hx, hy, hz];
            *vl = [
                (ax - hx as f64) as f32,
                (ay - hy as f64) as f32,
                (az - hz as f64) as f32,
            ];
            if hx < min_x {
                min_x = hx;
            }
            if hy < min_y {
                min_y = hy;
            }
            if hx > max_x {
                max_x = hx;
            }
            if hy > max_y {
                max_y = hy;
            }
        }
    }
    // Re-split the feature edges the same way so they track the mesh at scale.
    {
        let n = set.edge_verts.len();
        if set.edge_verts_low.len() != n {
            set.edge_verts_low = vec![[0.0; 3]; n].into();
        }
        for (v, vl) in set.edge_verts.iter_mut().zip(set.edge_verts_low.iter_mut()) {
            let ax = v[0] as f64 + vl[0] as f64;
            let ay = v[1] as f64 + vl[1] as f64;
            let az = v[2] as f64 + vl[2] as f64;
            let (hx, hy, hz) = (ax as f32, ay as f32, az as f32);
            *v = [hx, hy, hz];
            *vl = [
                (ax - hx as f64) as f32,
                (ay - hy as f64) as f32,
                (az - hz as f64) as f32,
            ];
        }
    }
    if min_x.is_finite() {
        set.world_aabb = [min_x, min_y, max_x, max_y];
    }
    set.recompute_aabb();
    set
}

/// Build a lightweight placement over immutable block-local geometry.
fn transform_block_mesh_lod_set(
    set: &MeshLodSet,
    xform: &document::types::Transform,
) -> MeshLodSet {
    use document::types::Vector3;
    let source = set.instance_source.clone().unwrap_or_else(|| {
        std::sync::Arc::new(model::mesh_model::MeshInstanceSource {
            handle: set.entity_handle().unwrap_or(Handle::new(0)),
            lods: set.lods.clone(),
            triangle_bvhs: model::mesh_model::new_triangle_bvh_slots(set.lods.len()),
            edge_verts: set.edge_verts.clone(),
            edge_verts_low: set.edge_verts_low.clone(),
            curved_gens: set.curved_gens.clone(),
            display_lods: set.display_lods.clone(),
            cut: None,
        })
    });
    let mut bounds = [
        f64::INFINITY,
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for x in [set.world_aabb[0], set.world_aabb[2]] {
        for y in [set.world_aabb[1], set.world_aabb[3]] {
            for z in [set.z_aabb[0], set.z_aabb[1]] {
                let point = xform.apply(Vector3::new(x as f64, y as f64, z as f64));
                for (axis, value) in [point.x, point.y, point.z].into_iter().enumerate() {
                    bounds[axis] = bounds[axis].min(value);
                    bounds[axis + 3] = bounds[axis + 3].max(value);
                }
            }
        }
    }
    MeshLodSet {
        lods: Default::default(),
        triangle_bvhs: Default::default(),
        effective_layer: set.effective_layer.clone(),
        backdrop: set.backdrop,
        material: set.material.clone(),
        face_materials: set.face_materials.clone(),
        visual_style: set.visual_style.clone(),
        complete: set.complete,
        edge_verts: Default::default(),
        edge_verts_low: Default::default(),
        edge_vert_colors: Vec::new(),
        curved_gens: Default::default(),
        metrics: set.metrics,
        brep_snaps: set.brep_snaps.clone(),
        world_aabb: [
            bounds[0] as f32,
            bounds[1] as f32,
            bounds[3] as f32,
            bounds[4] as f32,
        ],
        z_aabb: [bounds[2] as f32, bounds[5] as f32],
        instance_source: Some(source),
        instance_transform: Some(*xform),
        instance_handle: None,
        instance_path: Default::default(),
        instance_color: set.display_color(),
        edge_color: set.edge_color,
        edge_weight_px: set.edge_weight_px,
        instance_aabb: bounds
            .iter()
            .all(|value| value.is_finite())
            .then_some(bounds),
        cached_interaction_aabb: Default::default(),
        display_lods: Default::default(),
    }
}

#[derive(Clone, Copy, Debug)]
pub enum NavPerfOp {
    Pan,
    Zoom,
    Rotate,
    /// A message that changed geometry before the next rendered frame.
    Edit,
}

impl NavPerfOp {
    pub(in crate::scene) fn label(self) -> &'static str {
        match self {
            Self::Pan => "pan",
            Self::Zoom => "zoom",
            Self::Rotate => "rotate",
            Self::Edit => "edit",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct NavPerfSample {
    pub(in crate::scene) op: NavPerfOp,
    /// Message label that caused the sample.
    pub(in crate::scene) cause: &'static str,
    pub(in crate::scene) space: &'static str,
    pub(in crate::scene) mode: &'static str,
    pub(in crate::scene) started: iced::time::Instant,
    pub(in crate::scene) input_ms: f64,
    pub(in crate::scene) build_ms: f64,
}

#[derive(Clone)]
struct BlockMeshInherit {
    insert_color: [f32; 4],
    layer0_color: [f32; 4],
    insert_material: crate::scene::model::material_model::MeshMaterial,
    layer0_material: crate::scene::model::material_model::MeshMaterial,
}

#[derive(Clone)]
pub struct SceneLight {
    handle: Handle,
    /// Present when `color` must follow the current ByLayer color.
    color_layer: Option<String>,
    light_type: f32,
    position: [f64; 3],
    direction: [f32; 3],
    color: [f32; 3],
    intensity: f32,
    hotspot_cos: f32,
    falloff_cos: f32,
    attenuation_type: f32,
    attenuation_start: f32,
    attenuation_end: f32,
    cast_shadows: bool,
    shadow_softness: f32,
    shadow_map_size: u32,
    web_profile: [f32; 8],
    web_rotation: [f32; 3],
    web_enabled: bool,
}

/// One-shot presentation-cache refresh scope for REDRAW/REDRAWALL. Resolved to
/// concrete `ViewportInstance::instance_id`s at request time; `All` is the
/// superset and dominates. `Active` = current-input viewport (paper sheet in
/// paper space with nothing entered, D6).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewportRefreshScope {
    Active,
    All,
}

/// Entity membership in document order, keyed by geometry epoch.
type BlockMembers = (u64, HashMap<Handle, Vec<Handle>>);

/// Changes up to which the entity → block indexes are patched, not rebuilt.
const ENTITY_BLOCK_MAP_PATCH_LIMIT: usize = 64;

/// What count mode colours: see [`Scene::count_display`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CountDisplay {
    pub counted: HashSet<Handle>,
    pub errors: HashSet<Handle>,
    pub color: [f32; 4],
    pub error_color: [f32; 4],
}

pub use ocs_session::{
    plot_transparency, StoredPageSetup, LayerWalkState, ObjectIsolationState, SelectionSet, Session, UndoRecording, Visibility,
};

/// Selected handles, picked segments, the selected-only annotation
/// highlight built for them and the dimmed other scale representations.
type AnnotationSelectedEntry = (
    HashSet<Handle>,
    HashMap<Handle, std::collections::BTreeSet<usize>>,
    HashMap<Handle, std::collections::BTreeMap<u32, [f64; 3]>>,
    Arc<Vec<WireModel>>,
    Arc<Vec<WireModel>>,
);

pub struct Scene {
    /// Per-drawing memos the scene keeps between frames (`DrawingMemos`).
    pub memos: Box<DrawingMemos>,
    /// The drawing session (`Session`).
    pub session: Box<Session>,
    /// How layouts made in this session are set up on first opening (`LayoutSetup`).
    pub layout_setup: LayoutSetup,
    /// What this session's annotation edits carry between commands (`AnnotationEdits`).
    pub annotation_edits: AnnotationEdits,
    /// What this session knows of its composite surfaces' rebuilds.
    pub composite_rebuilds: composite_surface::CompositeRebuilds,
    /// Corridors and profile views, by what they are made from.
    pub civil_follow: civil_follow::CivilFollow,
    /// The titles and scale bars that follow layout viewports.
    pub view_marks: view_marks::ViewMarks,
    /// The block editor, BEDIT (`BlockEdit`).
    pub block_edit: BlockEdit,
    /// The tables being edited (`TableEdit`).
    pub table_edit: TableEdit,
    /// The view scales the rasters are made for and their pending redraw (`RasterRefresh`).
    pub raster_refresh: RasterRefresh,
    /// Conservative hints of what the drawing holds (`ContentHints`).
    pub content_hints: ContentHints,
    /// How the scene turns the drawing into wires frame to frame (`Tessellation`).
    pub tessellation: Box<Tessellation>,
    /// The counters the caches key on (`Epochs`).
    pub epochs: Epochs,
    /// Which entities got other extended data that nothing in the program
    /// reads, by [`Epochs::document_epoch`]; see [`Scene::note_record_changes`].
    /// In order; only the last entry of an entity matters.
    record_journal: Vec<(u64, Handle)>,
    /// The length at which `record_journal` drops its outdated entries.
    record_journal_limit: usize,
    /// What the scene builds for each entity it draws beyond wires (`EntityModels`).
    pub models: Box<EntityModels>,
    /// How the scene draws what it shows (`DisplaySettings`).
    pub display_settings: DisplaySettings,
    /// The drawing's parametric state as the session keeps it (`Parametrics`).
    pub parametrics: Box<Parametrics>,
    /// What the view highlights beyond the selection (`Highlights`).
    pub highlights: Box<Highlights>,
    /// The map behind the drawing: what the plugins offer and what the view lacks (`LiveMap`).
    pub live_map: live_map::LiveMap,
    /// How the drawing is looked at: camera, tiles and panes (`ViewState`).
    pub view_state: Box<ViewState>,
    /// What commands and tools show before they change the drawing (`Previews`).
    pub previews: Box<Previews>,
    /// The caches the renderer and the pickers derive from the drawing;
    /// none of them is part of the drawing (`RenderCaches`).
    pub caches: Box<RenderCaches>,
    pub selection: std::sync::Arc<std::cell::RefCell<SelectionState>>,
}

/// Per-drawing memos the scene keeps between frames: SDF text runs, hatch hosts, plot styles, the block visibility edit, whether annotations move wires, the centre-line source index and background images.
pub struct DrawingMemos {
    /// Cache of the gathered SDF text vertex list for one viewport, keyed on
    /// the wire-buffer content id. The glyph quads ride on each entity's wire
    /// (built by the tessellator); this caches the per-viewport gather so it is
    /// not re-walked every frame while the wire set is unchanged. Keyed on the
    /// wire content id so it re-gathers exactly when the wires (geometry or
    /// selection) change. See [`Scene::gather_text_verts`].
    /// Small map (not a single slot): a paper frame renders several wire
    /// sources (sheet + content viewports), each with its own stable content
    /// id — one slot would thrash between them every frame.
    sdf_text_cache:
        RefCell<HashMap<u64, std::sync::Arc<crate::scene::pipeline::text_set::TextSet>>>,
    /// Layer visibility changes since a `block_epoch` (`from`, `to`, and the
    /// definitions they touched): a cache built at `from` is brought to `to`
    /// by rebuilding only those definitions, not all of them (#2696).
    block_visibility_edits: Option<(u64, u64, HashSet<String>)>,
    /// For each `hatch_cache` entry, the top-level reference that draws each
    /// model (`Handle::NULL` for a fill drawn directly), index for index. Held
    /// with the list it describes, so an edit of one reference can replace
    /// just its fills instead of rebuilding every model.
    hatch_hosts:
        RefCell<HashMap<(Handle, String), (std::sync::Weak<Vec<HatchModel>>, Arc<Vec<Handle>>)>>,
    display_plot_style_cache:
        RefCell<HashMap<(String, String), Option<Arc<crate::catalog::plot_style::PlotStyleTable>>>>,
    /// Cached per-epoch: does annotation scale actually change wire geometry?
    /// PSLTSCALE is handled by a per-viewport GPU uniform, so only real
    /// annotative entities require a scale-specific resident set.
    annotation_affects_wires: std::cell::Cell<Option<(u64, bool)>>,
    /// The objects of a block that look different off the plan.
    off_plan_handles: RefCell<Option<((u64, Handle), Arc<HashSet<Handle>>)>>,
    /// The pictures and masks of views that see some at an angle.
    facing: RefCell<off_plan::FacingLists>,
    /// The nonprint markers of the model view, by geometry epoch.
    scene_markers: RefCell<Option<(u64, Arc<Vec<WireModel>>)>>,
    /// Whether a block definition holds an annotative member, by block epoch.
    blocks_hold_annotative: RefCell<Option<(u64, Arc<HashSet<String>>)>>,
    /// Whether the annotation scale reaches any fill, by geometry epoch.
    fills_follow_scale: std::cell::Cell<Option<(u64, bool)>>,
    /// Whether it reaches any solid or image, by block epoch.
    solids_follow_scale: std::cell::Cell<Option<(u64, bool)>>,
    /// Blocks the annotation scale reaches (annotative, or holding such
    /// content at any depth), by block epoch.
    scale_reaching_blocks: RefCell<Option<(u64, Arc<HashSet<String>>)>>,
    /// The last walk for fills placed through references, with what it was
    /// walked under: another viewport scale re-walks only the references the
    /// scale reaches (a full walk was ~70 ms on a large sheet set).
    instanced_fills: RefCell<HashMap<u64, InstancedFills>>,
    /// Centre-line source → carrier lines. Built on first use and dropped
    /// whenever an entity or an association may have changed, so an ordinary
    /// edit neither walks every line nor parses its xdata.
    associative_centerline_source_cache:
        RefCell<Option<crate::scene::centerline::CenterLineSourceIndex>>,
    /// The lines that follow another one, listed on the first edit after
    /// objects came or went.
    following_lines: RefCell<Option<Vec<Handle>>>,
    /// Memoized background image resolution to avoid repeated filesystem probes on each render frame.
    background_image_cache:
        RefCell<HashMap<String, Option<crate::scene::model::image_model::DecodedImage>>>,
}

impl DrawingMemos {
    fn new() -> Self {
        Self {
            sdf_text_cache: RefCell::new(HashMap::default()),
            block_visibility_edits: None,
            hatch_hosts: RefCell::new(HashMap::default()),
            display_plot_style_cache: RefCell::new(HashMap::default()),
            annotation_affects_wires: std::cell::Cell::new(None),
            off_plan_handles: RefCell::default(),
            facing: RefCell::default(),
            scene_markers: RefCell::new(None),
            blocks_hold_annotative: RefCell::new(None),
            fills_follow_scale: std::cell::Cell::new(None),
            solids_follow_scale: std::cell::Cell::new(None),
            scale_reaching_blocks: RefCell::new(None),
            instanced_fills: RefCell::new(HashMap::default()),
            associative_centerline_source_cache: RefCell::new(None),
            following_lines: RefCell::new(None),
            background_image_cache: RefCell::new(HashMap::default()),
        }
    }
}



/// How layouts made in this session are set up on first opening: which have
/// not been opened yet, and the plot style table their page setup takes.
pub struct LayoutSetup {
    /// Layouts created in this session and not opened yet: the first time
    /// one opens it gets the LAYOUTCREATEVIEWPORT viewport.
    pub unopened_layouts: std::collections::HashSet<String>,
    /// The plot style table a layout's page setup takes when it is
    /// initialized on first opening.
    pub new_layout_plot_style: String,
    /// LAYOUTCREATEVIEWPORT: a layout opened for the first time gets a
    /// viewport.
    pub create_viewport: bool,
}

impl LayoutSetup {
    fn new() -> Self {
        Self {
            unopened_layouts: Default::default(),
            new_layout_plot_style: String::new(),
            create_viewport: true,
        }
    }
}


/// What this session's annotation edits carry between commands: the last
/// dimension a chain may continue, the dimension variables typed at the
/// command line, and the notices about centre objects an edit detached.
pub struct AnnotationEdits {
    /// Last chain-compatible dimension created this session.
    /// Never reconstructed from loaded file handles.
    pub last_created_dimension: Option<Handle>,
    /// Dimension variables typed at the command line (DIMSCALE, DIMDEC, …):
    /// overrides of the named current dimension style that new dimensions
    /// take. Dropped once another style is current.
    pub dim_overrides: Option<(String, Vec<(i16, document::xdata::XDataValue)>)>,
    /// Messages for the command line about centre objects an edit just
    /// detached from their sources; the app prints and clears them.
    pub center_notices: Vec<String>,
}

impl AnnotationEdits {
    fn new() -> Self {
        Self {
            last_created_dimension: None,
            dim_overrides: None,
            center_notices: Vec::new(),
        }
    }
}


/// The block editor (BEDIT): the block record being edited, if any, and how
/// its constraint status is shown.
pub struct BlockEdit {
    pub block_constraint_status_mode: bool,
    block_constraint_status_colors: [String; 4],
    constraint_status_suppressed: std::cell::Cell<bool>,
    /// When `Some`, the active space is a BEDIT block editor (issue #261):
    /// rendering, picking and new-entity ownership are scoped to this block
    /// record's handle instead of the layout's, so only the block's own
    /// (block-local) entities are drawn and edited. `current_layout` stays
    /// "Model" so the rest of the Model-vs-paper code keeps model behaviour.
    pub block_edit_block: Option<Handle>,
}

impl BlockEdit {
    fn new() -> Self {
        Self {
            block_edit_block: None,
            block_constraint_status_mode: false,
            block_constraint_status_colors: ["8".into(), "2".into(), "3".into(), "1".into()],
            constraint_status_suppressed: std::cell::Cell::new(false),
        }
    }
}


/// The tables being edited: the fill grip being dragged, the cells it copied
/// from fields, the cell open in the in-place editor, and the tables whose
/// stored cell geometry the next save marks out of date.
pub struct TableEdit {
    /// The table whose fill grip is being dragged: its picked range stays
    /// drawn over the grip preview that hides it.
    pub table_fill_drag: Option<Handle>,
    /// The cells the table fill being dragged copied from field cells, made
    /// fields again when the drag is committed.
    pub table_fill_fields: Option<(Handle, Vec<crate::entities::table::FillPair>)>,
    /// The table whose cell is open in the in-place editor: the editor's
    /// picture hides it, but its row and column labels stay drawn.
    pub table_cell_editing: Option<Handle>,
    /// Tables added or changed since the drawing was opened or last saved:
    /// their stored cell geometry is marked out of date (flag 7) in the
    /// next save.
    tables_modified: HashSet<Handle>,
}

impl TableEdit {
    fn new() -> Self {
        Self {
            table_fill_drag: None,
            table_fill_fields: None,
            table_cell_editing: None,
            tables_modified: HashSet::default(),
        }
    }
}

/// Root entities a scene-graph walk visits (`Scene::content_walk_targets`).
type WalkTargets = Arc<rustc_hash::FxHashSet<Handle>>;

/// The view scales the underlay and OLE rasters are made for, and the raster
/// redraw a zoom step hands to a worker (`raster_reseed`).
pub struct RasterRefresh {
    /// The view scale the rasters of the underlays of model space are made
    /// for: the model view's, or with a sheet in view that of its viewports
    /// (`sheet_model_view`).
    underlay_scale: raster_scale::RasterScale,
    /// The view scale of the current layout, which its OLE pictures and the
    /// underlays on its sheet are made for.
    ole_scale: raster_scale::RasterScale,
    /// The rasters a zoom step asks a worker to draw (`raster_reseed`).
    pending_reseed: Option<raster_reseed::ReseedJob>,
    #[cfg(not(target_arch = "wasm32"))]
    viewport_rasters: HashMap<Handle, viewport_rasters::ViewportRasters>,
    /// Rasters `apply_reseed` just took: the bump it makes does not draw them
    /// again.
    fresh_images: HashSet<Handle>,
    /// Region-decoded images whose clip boundary alone was edited
    /// (`Scene::note_clip_edit`): the next bump cuts the picture shown and
    /// leaves reading the part now in view to a worker.
    recut_images: HashSet<Handle>,
    /// Handles of the OLE frames and underlays, in `entities()` order, for
    /// the `geometry_epoch` they were found at (`raster_source_handles`).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    raster_sources: std::cell::RefCell<Option<(u64, Vec<Handle>)>>,
    /// Shared copies of OLE frames handed to raster workers, each with the
    /// `geometry_epoch` it was taken at (`shared_ole`).
    ole_shares: std::cell::RefCell<HashMap<Handle, (u64, Arc<document::entities::Ole2Frame>)>>,
    /// The view scale the surfaces drawn with less detail were last checked
    /// at, and the contour step each was drawn with then.
    surface_view_scale: Option<u32>,
    surface_steps: HashMap<Handle, u64>,
    /// Whether the drawing holds region-decoded images, for the
    /// `geometry_epoch` it was found at (`has_region_images`).
    region_images: std::cell::Cell<Option<(u64, bool)>>,
}

impl RasterRefresh {
    /// Drops the lists of raster sources found for the current geometry
    /// epoch, so the next zoom step finds them again.
    fn forget_sources(&self) {
        self.region_images.set(None);
        *self.raster_sources.borrow_mut() = None;
    }

    fn new() -> Self {
        Self {
            underlay_scale: raster_scale::RasterScale::default(),
            ole_scale: raster_scale::RasterScale::default(),
            pending_reseed: None,
            #[cfg(not(target_arch = "wasm32"))]
            viewport_rasters: HashMap::default(),
            fresh_images: HashSet::default(),
            recut_images: HashSet::default(),
            raster_sources: std::cell::RefCell::new(None),
            ole_shares: std::cell::RefCell::new(HashMap::default()),
            surface_view_scale: None,
            surface_steps: HashMap::default(),
            region_images: std::cell::Cell::new(None),
        }
    }
}


/// Conservative hints of what the drawing holds (associative centres, dimension
/// associations, underlays, OLE frames, 3D faces, section objects, tables):
/// unknown until scanned, so the passes that need one skip most drawings.
pub struct ContentHints {
    /// Conservative association hint: unknown until scanned, then updated from
    /// changed entities. Retaining `true` after deletion only costs an extra scan.
    has_associative_centers: std::cell::Cell<Option<bool>>,
    /// Conservative hint for whether any DIMASSOC dimension association exists.
    /// Unknown until scanned; creating one sets it, and a coarse structural
    /// change re-opens the question. Lets most drawings skip the per-edit
    /// `document.objects` scan in `refresh_associative_dimensions`.
    has_dimension_associations: std::cell::Cell<Option<bool>>,
    /// Conservative hint for whether any Underlay entities exist in the document.
    pub has_underlays: std::cell::Cell<Option<bool>>,
    /// Conservative hint for whether any OLE2FRAME entities exist in the document.
    pub has_ole_frames: std::cell::Cell<Option<bool>>,
    /// Conservative hint for whether any Face3D entities exist in the document.
    pub has_face3d: std::cell::Cell<Option<bool>>,
    /// Conservative hint for whether any section object exists in the
    /// document. The live-section lookup runs on every resident patch.
    has_section_objects: std::cell::Cell<Option<bool>>,
    /// Conservative hint for whether any table exists in the document. The
    /// table-cell pick runs on every click.
    has_tables: std::cell::Cell<Option<bool>>,
    /// Whether the drawing holds a point cloud definition, for the
    /// (`geometry_epoch`, object count) it was found at: the answer walks
    /// every object and the point cloud passes ask on every frame (#3992).
    point_cloud_definition: std::cell::Cell<Option<(u64, usize, bool)>>,
}

impl ContentHints {
    fn new() -> Self {
        Self {
            has_associative_centers: std::cell::Cell::new(None),
            has_dimension_associations: std::cell::Cell::new(None),
            has_underlays: std::cell::Cell::new(None),
            has_ole_frames: std::cell::Cell::new(None),
            has_face3d: std::cell::Cell::new(None),
            has_section_objects: std::cell::Cell::new(None),
            has_tables: std::cell::Cell::new(None),
            point_cloud_definition: std::cell::Cell::new(None),
        }
    }
}


type LayerPickWires = std::sync::Weak<Vec<WireModel>>;
type LayerPickSender = iced::futures::channel::oneshot::Sender<LayerPickWires>;
pub type LayerPickReceiver = iced::futures::channel::oneshot::Receiver<LayerPickWires>;
type LayerPickDelivery = Box<std::sync::Mutex<Option<(LayerPickSender, LayerPickWires)>>>;

/// How the scene turns the drawing into wires frame to frame: the resident
/// wire sets and their memo, the complex-linetype atlases, the geometry
/// journal the incremental patches read, the GPU patch, the interaction
/// index bookkeeping and the last tessellation's timings.
pub struct Tessellation {
    /// The step of scale the outlines of highlighted solids were last built
    /// for in each view (its viewport handle and model tile; see
    /// `outline_detail`). A view that is being zoomed keeps its step until
    /// it rests.
    outline_steps: RefCell<HashMap<(Handle, Option<usize>), Option<i32>>>,
    /// Per wire-source `(geometry_epoch, draw_depth_generation, gathered text)` of the most recent
    /// SDF-text build. When a new content id misses the cache but the journal
    /// shows no text-bearing entity changed since that epoch, the same glyphs
    /// are reused instead of re-walking every wire — an edit on plain geometry
    /// never rebuilds the text. Keyed by the render source (sheet / tile /
    /// content viewport / implicit view): a paper frame gathers several wire
    /// sets in one frame, and a single slot handed the sheet's glyphs to the
    /// content viewports, hiding every model-space text entity (#403).
    last_sdf_text: RefCell<
        HashMap<
            u64,
            (
                u64,
                u64,
                std::sync::Arc<crate::scene::pipeline::text_set::TextSet>,
            ),
        >,
    >,
    /// Lazily rebuilt snapshot of every selectable group's member list, keyed
    /// by `(groups_epoch, PICKSTYLE group bit)`. Group-selection expansion used
    /// to scan ALL document objects on every pointer move, box-preview tick and
    /// rendered frame; with the snapshot those walk only the groups.
    groups_snapshot: RefCell<
        Option<(
            u64,
            bool,
            std::sync::Arc<Vec<(Handle, std::sync::Arc<Vec<Handle>>)>>,
        )>,
    >,
    /// Cached per-frame `ViewportData` interaction sets (bit-encoded
    /// `(selection_generation, hover_generation)` keys → selected handles,
    /// hover handles, selected signature). Building them used to clone the
    /// selected set, expand the hover set and hash the selection on EVERY
    /// rendered frame per viewport — idle CPU that scaled with the selection
    /// size even when nothing moved. The two generations cover every input:
    /// selection mutations, sub-segment picks and table-cell picks all bump
    /// the selection generation; hover sets bump the hover one.
    viewport_interaction_sets: RefCell<
        Option<(
            u64,
            u64,
            std::sync::Arc<rustc_hash::FxHashSet<Handle>>,
            std::sync::Arc<rustc_hash::FxHashSet<Handle>>,
            u64,
        )>,
    >,
    /// Cached tessellation of all visible entity wires for the current layout.
    /// Keyed by `(geometry_epoch, camera_generation)` so a camera change
    /// invalidates the cull-dependent wire list as well as a geometry change.
    /// Uses `Arc` so `build_primitive()` avoids a full Vec clone during navigation.
    /// The middle `u64` is the set's [`WIRE_CONTENT_GEN`] content id.
    wire_cache: RefCell<Option<((u64, u64), u64, WireSet)>>,
    /// Latest large source requested for off-thread preparation. A matching
    /// cache miss returns no candidates temporarily instead of scanning the
    /// entire scene on the UI thread.
    interaction_index_pending_key: std::cell::Cell<Option<(u64, usize)>>,
    layer_pick_source: RefCell<Option<(u64, LayerPickSender)>>,
    /// Geometry-journal replay for the overlay base, keyed on (base epoch,
    /// geometry epoch, space key). Pointer moves consult the overlay base
    /// several times per gesture; replay the journal once per key instead
    /// of once per consult.
    interaction_overlay_changes: RefCell<Option<OverlayChanges>>,
    /// Pending REDRAW force set, keyed by viewport `instance_id`. Populated by
    /// `request_refresh` and drained per-id by `refresh_consume` from whichever
    /// builder owns that instance. Never touches geometry_epoch/block_epoch.
    pending_refresh: std::cell::RefCell<rustc_hash::FxHashSet<u64>>,
    /// Wall time (ms) of the most recent wire re-tessellation
    /// on a wire-cache miss in `model_tile_wires_arc` / `paper_sheet_wires_arc`.
    /// Stays at the last value while the cache is hit (idle pan/zoom on a warm
    /// cache reads ~0). Surfaced by the frame-budget HUD (Phase 5.3).
    pub last_tess_ms: std::cell::Cell<f32>,
    /// Wire count produced by that most recent re-tessellation.
    pub last_tess_wires: std::cell::Cell<usize>,
    /// Content id ([`WIRE_CONTENT_GEN`]) of the Model wire set returned by the
    /// most recent `model_tile_wires_arc` call — stamped when the static set is
    /// (re)built, otherwise the held value. `build_primitive` reads it right
    /// after the call to gate GPU wire re-upload. 0 = none yet.
    pub last_model_wire_gen: std::cell::Cell<u64>,
    /// Minimum protected resident-wire count during transient off-screen layout
    /// switches so capturing another layout cannot evict live viewports.
    pub transient_prune_floor: std::cell::Cell<usize>,
    /// SDF glyph-atlas generation this scene's caches were built against.
    /// When the atlas grows or re-bakes, every cached glyph quad (resident
    /// sets, block caches, projected viewport copies) addresses the wrong
    /// tile; `update` compares against the live generation and rebuilds.
    pub last_atlas_generation: std::cell::Cell<u64>,
    /// Unified static-hold wire cache — ONE infrastructure for EVERY space
    /// (Model tiles, BEDIT block editor, the paper sheet block, and paper
    /// content viewports): the FULL, un-culled, LOD-free tessellation per
    /// `(block, ambient bg, anno scale, vp-frozen set)` key, held resident and
    /// reused for every camera. Each entry carries a stable
    /// [`WIRE_CONTENT_GEN`] id so the GPU upload gate and `render_signature`
    /// can tell "same content" from "changed" — no per-frame re-upload and no
    /// camera-keyed re-tessellation anywhere. Rebuilt per key when
    /// `geometry_epoch` changes; stale entries evicted on insert.
    #[allow(clippy::type_complexity)]
    resident_wire_sets: RefCell<HashMap<u64, ResidentWireSet>>,
    idle_wire_charge: RefCell<Option<resident_wires::IdleWireCharge>>,
    /// The plain wires' geometry of each object whose walked complex linetypes
    /// follow the scale ([`WireModel::follows_scale`]), from its last
    /// tessellation. Every viewport's set tessellates such an object again,
    /// and the shared base holds it too: the wires that come out the same
    /// share this geometry instead of a copy per set. Weak, so a geometry no
    /// set holds any more is not kept for this.
    walk_plain_geoms: RefCell<HashMap<Handle, Vec<std::sync::Weak<WireGeom>>>>,
    model_view_wires: RefCell<Option<resident_wires::ModelViewWires>>,
    /// The wires of the views that do not look straight down, newest last.
    off_plan_wires: RefCell<Vec<off_plan::OffPlanWires>>,
    /// Set while wires of such a view are made.
    off_plan: std::cell::Cell<bool>,
    /// Cached `selected ∪ hover` handle set for the GPU xray overlay, keyed by
    /// `selection_generation`. Rebuilt only when the selection changes so
    /// `build_primitive` doesn't clone the set every frame.
    /// Per-entity tessellation memo for the culled Model render path (Phase
    /// 2.2). Maps a top-level handle to its already-tessellated wires so a
    /// single-entity edit re-tessellates only the changed entity and reuses the
    /// rest, instead of re-running the whole model. Keyed implicitly by
    /// `tess_memo_guard` (tol / view / anno / offset / bg); a guard mismatch
    /// (zoom, layout, …) clears it. `bump_geometry` clears it (structural
    /// change); `mark_entity_dirty` drops one handle (incremental edit).
    tess_memo: RefCell<slot_table::MemoRuns>,
    /// Hash of the tessellation parameters `tess_memo` was built under. When
    /// the current call's parameters differ, the memo is stale and cleared.
    tess_memo_guard: std::cell::Cell<u64>,
    /// Camera-independent model tessellation, separate from the culled memo.
    resident_tess_memo: RefCell<slot_table::MemoRuns>,
    /// The resident set `resident_tess_memo`'s `InSet` runs read from.
    resident_memo_backing: RefCell<MemoBacking>,
    /// Set while `resident_wires_for` assembles a set that will become the
    /// memo's backing; new runs then go straight into it (`Pending`).
    building_resident_set: std::cell::Cell<bool>,
    /// Told how much of a resident set is tessellated (0..=1000) while a
    /// drawing opens. `None` afterwards.
    open_progress: RefCell<Option<OpenGeometryProgress>>,
    /// How complex linetypes are walked in the viewport whose resident set is
    /// being read or built. `None` outside one, or where nothing depends on it.
    viewport_complex_lt: std::cell::Cell<Option<viewport_walk::ViewportLt>>,
    /// Set while the scale-free base set is read or built
    /// ([`Scene::model_base_wires`]): the objects the annotation scale
    /// reaches, left out of it (each view draws them from its own overlay).
    base_exclude: RefCell<Option<Arc<HashSet<Handle>>>>,
    /// `base_exclude`'s set, by the dependency index it was read from.
    /// Keyed also by [`Scene::base_fade_sources`]' signature.
    base_reached: RefCell<Option<(std::sync::Weak<SceneDependencyIndex>, u64, Arc<HashSet<Handle>>)>>,
    /// [`Scene::late_scale_objects`], by the geometry epoch and the number of
    /// objects edited since the dependency index was built.
    base_late: RefCell<((u64, usize), Arc<Vec<Handle>>, u64)>,
    /// The signature a base set's key mixes for `base_exclude`; its family
    /// key mixes only the annotation part, so a base of another lock set is
    /// derived from this one.
    base_exclude_sig: std::cell::Cell<u64>,
    base_family_sig: std::cell::Cell<u64>,
    /// The faded objects of the previous and the current base, which a base
    /// derived across a lock change re-gates.
    base_fade_handles: RefCell<(Arc<HashSet<Handle>>, Arc<HashSet<Handle>>)>,
    /// What each viewport's complex linetypes are baked at. It stays put
    /// while the view moves, so a wheel tick doesn't rebuild the resident set.
    viewport_complex_lt_baked: RefCell<HashMap<Handle, viewport_walk::ViewportLtBake>>,
    /// The walks a worker makes for viewports at rest at a new scale, by
    /// viewport ([`Scene::make_walks_ahead`]), and the one that asked last.
    walks_ahead: RefCell<HashMap<Handle, viewport_walk::WalksAhead>>,
    walks_wanted: std::cell::Cell<Option<(Handle, viewport_walk::ViewportLtBake)>>,
    /// The resident set each viewport was last drawn from.
    viewport_sets: RefCell<HashMap<Handle, viewport_walk::ViewportSet>>,
    /// [`viewport_walk::WALKS_AHEAD_POINTS`], which a test lowers.
    walks_ahead_points: std::cell::Cell<usize>,
    /// Set while a plot reads a viewport's set: its complex linetypes are
    /// walked at the current scale, with no pixel to leave a pattern under.
    complex_lt_plot: std::cell::Cell<bool>,
    /// Set while a plot's lines and texts are gathered ([`Scene::plotting`]).
    plotting: std::cell::Cell<bool>,
    /// Annotation, background and viewport signature.
    resident_tess_guard: std::cell::Cell<u64>,
    /// The draw-depth generation both memos were filled under: see
    /// [`Scene::drop_memos_for_moved_depths`].
    memo_depth_generation: std::cell::Cell<u64>,
    /// The same, by part ([`tess_memo_guard_parts`]): a change of only the
    /// annotation scale or the background drops just the runs depending on
    /// it, so switching between Model and a layout keeps the rest.
    resident_tess_guard_parts: std::cell::Cell<Option<(u64, u64, u64)>>,
    /// The SDF atlas generation the resident memo's text was built under.
    resident_tess_atlas: std::cell::Cell<u64>,
    /// The same for `tess_memo`.
    tess_memo_atlas: std::cell::Cell<u64>,
    /// The complex-linetype factor ([`Scene::viewport_complex_lt_guard`]) the
    /// resident memo's complex-linetype runs were built under.
    resident_tess_complex_lt: std::cell::Cell<u64>,
    /// The same for `tess_memo`.
    tess_memo_complex_lt: std::cell::Cell<u64>,
    /// The resident memo built under the other background (the Model view's
    /// while a sheet is shown, or the reverse), parked instead of dropped.
    parked_resident_memo: RefCell<Option<Box<ParkedMemo>>>,
    /// Bumped wherever the resident memo loses runs past the geometry
    /// journal: a memo parked before such a drop is not taken back.
    resident_memo_drops: std::cell::Cell<u64>,
    /// Per-mutation delta journal: which handles changed on each `geometry_epoch`
    /// bump. Bounded ring ([`GEOMETRY_JOURNAL_CAP`]); a derived cache replays the
    /// entries past its last-synced epoch and patches per-handle instead of
    /// re-walking the whole document. See [`Scene::replay_since`].
    geometry_deltas: RefCell<std::collections::VecDeque<GeometryDelta>>,
    /// Before-category hints staged by erase/history immediately before the
    /// entity disappears, then consumed by the matching geometry delta.
    pending_removed_categories: RefCell<HashMap<Handle, u16>>,
    /// Highest epoch whose delta has been evicted from the ring. A consumer
    /// synced older than this can't be caught up incrementally → full rebuild.
    geometry_journal_floor: std::cell::Cell<u64>,
    /// Count of resident-set rebuilds served by the incremental patch rather than
    /// a full re-tessellation. Diagnostics + a hook for the oracle test to prove
    /// the fast path is actually exercised (not silently always falling back).
    resident_patch_hits: std::cell::Cell<u64>,
    /// Count of resident sets that were assembled whole, because no patch
    /// could bring the kept set up to date. With `resident_patch_hits` it
    /// tells a test how a step updated the display.
    resident_full_builds: std::cell::Cell<u64>,
    /// Count of entities the incremental patch has tessellated, whether it
    /// then went in or declined: what a declined patch cost before the full
    /// build did the work again.
    resident_patch_tessellated: std::cell::Cell<u64>,
    /// Handoff for the GPU wire arena (`OCS_WIRE_GPU_PATCH`): when the MODEL
    /// resident set was brought up to date by an incremental patch, this records
    /// `(prev_gen, new_gen, changed handles)` so the render layer can patch just
    /// those entities' instance slabs instead of re-uploading every wire. The
    /// render layer matches `new_gen` against the viewport's content id and
    /// `prev_gen` against what the GPU currently holds; a mismatch just rebuilds.
    ///
    /// Keyed by the viewport whose resident set it belongs to. It used to be a
    /// single slot, and on a paper layout with two content viewports that was
    /// the whole reason dragging was slow: each viewport's full rebuild
    /// cleared the other's pending handoff, so neither ever had one, every
    /// `arena-base` test failed, and every dragged pointer move paid a full
    /// ~90 ms `arena-build` per viewport instead of an in-place patch. The
    /// sets are independent and already carry their own generations, so they
    /// get their own entries.
    model_wire_gpu_patch: RefCell<HashMap<Option<Handle>, (u64, u64, Arc<WireGpuPatch>, bool)>>,
    /// Patches for viewport sets with frozen layers left out, by the
    /// derived content id they lead to: `(base id, patch)`.
    frozen_wire_gpu_patch: RefCell<HashMap<u64, (u64, Arc<WireGpuPatch>)>>,
}

impl Tessellation {
    fn new() -> Self {
        Self {
            outline_steps: RefCell::new(HashMap::default()),
            last_sdf_text: RefCell::new(HashMap::default()),
            groups_snapshot: RefCell::new(None),
            viewport_interaction_sets: RefCell::new(None),
            wire_cache: RefCell::new(None),
            interaction_index_pending_key: std::cell::Cell::new(None),
            layer_pick_source: RefCell::new(None),
            interaction_overlay_changes: RefCell::new(None),
            pending_refresh: std::cell::RefCell::new(rustc_hash::FxHashSet::default()),
            last_tess_ms: std::cell::Cell::new(0.0),
            last_tess_wires: std::cell::Cell::new(0),
            last_model_wire_gen: std::cell::Cell::new(0),
            transient_prune_floor: std::cell::Cell::new(0),
            last_atlas_generation: std::cell::Cell::new(crate::scene::text::sdf_atlas::generation()),
            resident_wire_sets: RefCell::new(HashMap::default()),
            idle_wire_charge: RefCell::new(None),
            walk_plain_geoms: RefCell::new(HashMap::default()),
            model_view_wires: RefCell::new(None),
            off_plan_wires: RefCell::default(),
            off_plan: std::cell::Cell::new(false),
            tess_memo: RefCell::new(Default::default()),
            tess_memo_guard: std::cell::Cell::new(0),
            resident_tess_memo: RefCell::new(Default::default()),
            resident_memo_backing: RefCell::new(MemoBacking::default()),
            building_resident_set: std::cell::Cell::new(false),
            open_progress: RefCell::new(None),
            viewport_complex_lt: std::cell::Cell::new(None),
            base_exclude: RefCell::new(None),
            base_reached: RefCell::new(None),
            base_late: RefCell::new(Default::default()),
            base_exclude_sig: std::cell::Cell::new(0),
            base_family_sig: std::cell::Cell::new(0),
            base_fade_handles: RefCell::new(Default::default()),
            viewport_complex_lt_baked: RefCell::new(HashMap::default()),
            walks_ahead: RefCell::default(),
            walks_wanted: std::cell::Cell::new(None),
            viewport_sets: RefCell::default(),
            walks_ahead_points: std::cell::Cell::new(viewport_walk::WALKS_AHEAD_POINTS),
            complex_lt_plot: std::cell::Cell::new(false),
            plotting: std::cell::Cell::new(false),
            resident_tess_guard: std::cell::Cell::new(0),
            memo_depth_generation: std::cell::Cell::new(0),
            resident_tess_guard_parts: std::cell::Cell::new(None),
            resident_tess_atlas: std::cell::Cell::new(0),
            tess_memo_atlas: std::cell::Cell::new(0),
            resident_tess_complex_lt: std::cell::Cell::new(0),
            parked_resident_memo: RefCell::new(None),
            resident_memo_drops: std::cell::Cell::new(0),
            tess_memo_complex_lt: std::cell::Cell::new(0),
            geometry_deltas: RefCell::new(std::collections::VecDeque::new()),
            pending_removed_categories: RefCell::new(HashMap::default()),
            geometry_journal_floor: std::cell::Cell::new(0),
            resident_patch_hits: std::cell::Cell::new(0),
            resident_full_builds: std::cell::Cell::new(0),
            resident_patch_tessellated: std::cell::Cell::new(0),
            model_wire_gpu_patch: RefCell::new(HashMap::default()),
            frozen_wire_gpu_patch: RefCell::new(HashMap::default()),
        }
    }
}


/// The counters the caches key on: the camera generation and the geometry,
/// projection, block, group, layout, scale and UCS epochs, the draw-depth
/// generation, and the render id with its lifetime token.
pub struct Epochs {
    pub camera_generation: u64,
    /// Incremented whenever geometry-affecting state changes (entities, selection,
    /// preview wires, layer visibility, layout). The GPU pipeline uses this to
    /// skip re-uploading unchanged geometry buffers every frame.
    pub geometry_epoch: u64,
    /// Last uninterrupted run of camera-only edits in a floating viewport.
    /// (latest geometry epoch, moved viewport, epoch before the run).
    viewport_motion: Option<(u64, Handle, u64)>,
    /// The geometry epoch [`Scene::show_arrived`] raised, and the epoch of
    /// the drawing it shows.
    shown_of: Option<(u64, u64)>,
    /// Advanced, from the same counter, by a change to extended data that
    /// nothing in the program reads. Whoever draws ignores it; whoever asks
    /// whether the document changed uses [`Epochs::document_epoch`].
    record_epoch: u64,
    /// Geometry epoch represented by the model bounds cached on the live
    /// camera. Projection and orientation changes refresh those bounds through
    /// the same filtered fit path when this falls behind `geometry_epoch`.
    projection_bounds_epoch: std::cell::Cell<u64>,
    /// Separate epoch for the (expensive) block-definition tessellation cache.
    /// Bumped together with `geometry_epoch` by `bump_geometry`, but NOT by
    /// `bump_geometry_no_blocks` — so edits that provably can't change any
    /// block definition (drawing a top-level entity, grip-moving an
    /// entity/insert) re-tessellate only the visible wires (~baseline cost)
    /// instead of rebuilding every block defn (the edit-time spike).
    pub block_epoch: u64,
    /// Process-wide identity of this scene, so that viewports of different
    /// documents sharing the renderer keep separate GPU slots (#2304).
    render_id: u64,
    render_lifetime: Arc<()>,
    /// Bumped whenever a group object is created, edited, or removed, and by
    /// undo / redo (which can restore any of them). Invalidates
    /// [`Scene::groups_snapshot`] so the next rollover sees the new groups.
    pub groups_epoch: u64,
    /// Bumped whenever a selection set saved by name is written, renamed or
    /// deleted, and by undo / redo. The Selection Sets palette keys its rows
    /// on it.
    pub named_selections_epoch: u64,
    /// Bumped when a full draw-order rebuild can move existing depths.
    /// Cached uploads compare it before reusing baked depth values.
    draw_depth_generation: std::cell::Cell<u64>,
    /// The geometry epoch at which existing depths last moved. The journal
    /// does not name such a rebuild when additions alone caused it.
    draw_depths_moved_epoch: std::cell::Cell<u64>,
    /// [`draw_depth_entry_print`] summed over the depths now served, for
    /// model content (every block but the sheets) and for the sheets (every
    /// block but model space), kept through incremental patches. A full
    /// rebuild that hands back the same depths for one keeps its generation
    /// in `draw_depth_side_generations`, so nothing baked with them rebuilds:
    /// a viewport made on a sheet no longer rebuilt every viewport's model.
    draw_depth_prints: std::cell::Cell<[u64; 2]>,
    draw_depth_side_generations: std::cell::Cell<[u64; 2]>,
    /// Bump on any Layout object insert/remove/rename/reorder.
    layout_epoch: u64,
    /// Bump on any annotation-scale list mutation.
    scale_epoch: u64,
    /// Bump on any named-UCS table mutation (UCS SAVE / DELETE / RENAME,
    /// record-API patch, file-open, undo Full-swap).
    ucs_epoch: u64,
}

impl Epochs {
    fn record_viewport_motion(&mut self, previous: u64, moved: Handle) {
        let start = match self.viewport_motion {
            Some((last, handle, start)) if last == previous && handle == moved => start,
            _ => previous,
        };
        self.viewport_motion = Some((self.geometry_epoch, moved, start));
    }

    /// The other floating viewports still show exactly the same model.
    /// Any intervening edit, including a change to a dependent entity,
    /// ends reuse without needing to inspect or retain the change journal.
    fn viewport_frame_epoch(&self, viewport: Handle) -> u64 {
        match self.viewport_motion {
            Some((last, moved, start)) if last == self.geometry_epoch && moved != viewport => start,
            _ => self.geometry_epoch,
        }
    }

    /// Advances with every change to the document, drawn or not.
    pub fn document_epoch(&self) -> u64 {
        self.geometry_epoch.max(self.record_epoch)
    }

    fn new() -> Self {
        Self {
            camera_generation: 0,
            geometry_epoch: GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed),
            viewport_motion: None,
            shown_of: None,
            record_epoch: 0,
            projection_bounds_epoch: std::cell::Cell::new(0),
            block_epoch: GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed),
            render_id: GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed),
            render_lifetime: Arc::new(()),
            groups_epoch: 0,
            named_selections_epoch: 0,
            draw_depth_generation: std::cell::Cell::new(0),
            draw_depths_moved_epoch: std::cell::Cell::new(0),
            draw_depth_prints: std::cell::Cell::new([0; 2]),
            draw_depth_side_generations: std::cell::Cell::new([0; 2]),
            layout_epoch: 0,
            scale_epoch: 0,
            ucs_epoch: 0,
        }
    }
}


/// What the scene builds for each entity it draws beyond wires: the hatch
/// fills, the meshes of solids and surfaces (in model space and in blocks),
/// the solid B-reps, the raster images, and where materials are read from.
pub struct EntityModels {
    /// GPU render data for hatch fills, keyed by the DXF entity Handle.
    pub hatches: HashMap<Handle, HatchModel>,
    /// GPU render data for solid meshes (the kernel Shell/Solid tessellation).
    /// Top-level (layout-owned) solids only, stored in the offset-relative
    /// render frame and drawn flat.
    pub meshes: HashMap<Handle, MeshLodSet>,
    /// Directory of the opened drawing, used to resolve relative AcDbMaterial
    /// bitmap maps. `None` for unsaved drawings and browser uploads.
    pub material_base_dir: Option<std::path::PathBuf>,
    /// Meshes of block-definition solids, kept in *block-local* coordinates
    /// (no world_offset). They are not drawn directly; each INSERT of the
    /// owning block emits a transformed instance so a block placed at an
    /// INSERT scale renders at the right size. (#123)
    pub block_meshes: HashMap<Handle, MeshLodSet>,
    /// Kernel B-reps used by solid operations and exact-geometry saves.
    pub solid_models: HashMap<Handle, ocs_solid::model::Brep>,
    /// GPU render data for raster images (RasterImage entities), keyed by handle.
    pub images: HashMap<Handle, ImageModel>,
    /// Solids whose meshes the open left to a background job: a mesh rebuild
    /// skips them, and the job's meshes are installed with
    /// [`Scene::install_deferred_meshes`].
    pub pending_meshes: std::collections::HashSet<Handle>,
    pub early_block_mesh: Option<EarlyBlockMesh>,
}

impl EntityModels {
    fn new() -> Self {
        Self {
            pending_meshes: Default::default(),
            early_block_mesh: None,
            hatches: HashMap::default(),
            meshes: HashMap::default(),
            material_base_dir: None,
            block_meshes: HashMap::default(),
            solid_models: HashMap::default(),
            images: HashMap::default(),
        }
    }
}


/// How the scene draws what it shows: the selection colour, effect and
/// widening, edge colour and occluded edges, transparency, the model
/// lineweight scale, the annotation scale and the local extent and centre.
pub struct DisplaySettings {
    /// Color used to draw the selection highlight overlay wires (SELECTIONEFFECTCOLOR).
    pub selection_color: [f32; 4],
    /// Whether selection visual effect (glow/highlight) is enabled (SELECTIONEFFECT).
    pub selection_effect: bool,
    /// Extra screen pixels the selection highlight is drawn wider.
    pub selection_widen: f32,
    /// Screen pixels the selection halo reaches beyond the object.
    pub selection_halo: f32,
    /// VSEDGECOLOR: edge colour of the shaded-with-edges modes (`None`: black).
    pub edge_color: Option<[u8; 3]>,
    /// VSOCCLUDEDEDGES: HiddenLine draws the edges behind faces dashed.
    pub occluded_edges: bool,
    /// Whether entity transparency is honoured on screen. When false the
    /// wire shader forces every line opaque (a uniform toggle, no retessellate).
    pub transparency_display: bool,
    /// User-adjustable model-space lineweight preview multiplier.
    pub model_lineweight_scale: f32,
    /// LINESMOOTHING: soft line edges; off draws them with sharp pixels (a
    /// uniform toggle, no retessellate).
    pub line_smoothing: bool,
    /// The Options override that shows lineweights in every drawing,
    /// whatever its own `$LWDISPLAY` says (#4932).
    pub lineweights_always: bool,
    /// Dense model-space cluster half-span used for viewport recovery.
    pub local_extent_max: f32,
    /// Dense model-space cluster median used for viewport recovery.
    pub local_center: [f64; 2],
    /// Current annotation scale (CANNOSCALE equivalent).
    /// Multiplier applied to Text/MText/Dimension sizes during tessellation.
    /// 1.0 = no scaling. 50.0 = "1:50" drawing scale.
    pub annotation_scale: f32,
    /// SELECTIONANNODISPLAY: 1 shows a selected annotative object's other
    /// scale representations dimmed, 0 hides them.
    pub selection_anno_display: i16,
    /// ANNOMONITOR: 1 marks dimensions whose association no longer resolves.
    pub anno_monitor: i16,
    /// VPAREAS: the Model view outlines the area of each layout viewport.
    pub viewport_areas: bool,
    /// PICKLOCKED: objects on a locked layer can be selected (they are never
    /// editable). Off takes them out of every selection; they stay visible
    /// and snappable.
    pub pick_locked: bool,
    /// The profile's fade ratios (`block_cache::Fades`).
    pub display_options: crate::scene::cache::block_cache::DisplayOptions,
    /// VSEDGESMOOTH: the crease angle in degrees the meshes draw their
    /// edges at (`entities::mesh::crease_edges`).
    pub edge_smooth: f32,
}

impl Scene {
    /// Whether lines are drawn at their lineweights on screen: the
    /// drawing's `$LWDISPLAY`, or the Options override for every drawing.
    pub fn lineweights_shown(&self) -> bool {
        self.display_settings.lineweights_always || self.session.lineweights_on_screen()
    }
}

impl DisplaySettings {
    fn new() -> Self {
        Self {
            selection_color: crate::scene::model::wire_model::WireModel::SELECTED,
            selection_widen: 0.0,
            selection_halo: 8.0,
            edge_color: None,
            occluded_edges: false,
            selection_effect: true,
            transparency_display: true,
            model_lineweight_scale: 1.0,
            line_smoothing: true,
            lineweights_always: false,
            local_extent_max: 1e9,
            local_center: [0.0, 0.0],
            annotation_scale: 1.0,
            selection_anno_display: 1,
            anno_monitor: -2,
            viewport_areas: false,
            pick_locked: true,
            display_options: cache::block_cache::profile_display_options(),
            edge_smooth: crate::entities::mesh::DEFAULT_EDGE_SMOOTH,
        }
    }
}


/// What the constraints an edit took out leave behind.
#[derive(Debug, Default)]
#[must_use]
pub struct ConstraintLeftovers {
    dimensions: Vec<Handle>,
    parameters: Vec<String>,
}

/// The drawing's parametric state as the session keeps it: the constraint
/// sets and what a solve moved, how constraints and dynamic dimensions are
/// shown and hidden, the named parameters and the native graph fingerprint.
pub struct Parametrics {
    /// Handles a constraint addition's solve moved that the command did not
    /// name. The result driver clears the list at the outermost result and
    /// drains it once that result is applied; a command that adds constraints
    /// without a result drains it itself.
    pub constraint_network_moves: Vec<Handle>,
    /// Scratch list a solve fills with the entities it moved, whether or not
    /// anyone asked for a report. Only a constraint addition copies it into
    /// `constraint_network_moves`; every other solve drops it.
    solve_moved: Vec<Handle>,
    /// The edit being written trims its objects (FILLET, TRIM, BREAK): a
    /// constrained end it moves lets go instead of pulling the edit back.
    pub edit_cuts_ends: bool,
    /// CONSTRAINTNAMEFORMAT: what a dynamic dimension's text shows —
    /// 0 the parameter name, 1 the value, 2 `name=value`.
    pub constraint_name_format: u8,
    /// DYNCONSTRAINTDISPLAY: whether dynamic dimensions draw at all.
    pub dynamic_constraint_display: bool,
    /// Dynamic dimensions DCHIDE or DYNCONSTRAINTDISPLAY 0 keep off screen.
    hidden_dynamic_dimensions: HashSet<Handle>,
    /// The camera generation the dynamic dimensions were last scaled for.
    dynamic_dimension_camera_gen: Option<u64>,
    /// Session-only visibility overrides for constraint glyphs.
    hidden_parametric_constraints: HashSet<(
        parametric_constraints::ParametricScope,
        parametric_constraints::ConstraintId,
    )>,
    /// Constraint glyphs explicitly shown through the constraint-bar commands.
    shown_parametric_constraints: HashSet<(
        parametric_constraints::ParametricScope,
        parametric_constraints::ConstraintId,
    )>,
    /// Bumped on every parametric-constraint-set mutation (add / remove /
    /// metadata edit / visibility override / whole-set restore). The
    /// constraint-glyph memoization keys on this so a stale cache can never
    /// outlive the edit that invalidated it — a missed bump is a
    /// correctness bug (stale glyphs), not just a perf miss.
    constraints_epoch: u64,
    /// Content hash of the constraint model as of the last
    /// `sync_native_parametric_graph`, letting geometry-only edits skip the
    /// graph rebuild. `None` until the first sync records one.
    native_graph_fingerprint: Option<u64>,
}

impl Parametrics {
    fn new() -> Self {
        Self {
            constraint_network_moves: Vec::new(),
            solve_moved: Vec::new(),
            edit_cuts_ends: false,
            constraint_name_format: 2,
            dynamic_constraint_display: true,
            hidden_dynamic_dimensions: HashSet::default(),
            dynamic_dimension_camera_gen: None,
            hidden_parametric_constraints: HashSet::default(),
            shown_parametric_constraints: HashSet::default(),
            constraints_epoch: 0,
            native_graph_fingerprint: None,
        }
    }
}


/// What the view highlights beyond the selection: the entity under the cursor
/// and what it expands to, the constraint and box hover highlights, the DUCS
/// face, the picked face, the count display and control-vertex nets.
pub struct Highlights {
    /// COUNT mode colours: counted references in COUNTCOLOR, overlapping
    /// duplicates in COUNTERRORCOLOR, everything else faded. `None` outside
    /// count mode.
    pub count_display: Option<CountDisplay>,
    /// Entity drawn with the selection-highlight colour without being part
    /// of the real selection — used to preview a row in the cycling list box.
    pub hover_highlight: Option<Handle>,
    /// The raw selectable-group expansion of `hover_highlight`, kept in sync
    /// by [`Scene::set_hover_highlight`]. Storing it lets
    /// [`Scene::hover_highlight_handles`] — called every rendered frame —
    /// reuse the expansion instead of re-running the group scan, and lets
    /// `set_hover_highlight` compare old vs new contribution without a second
    /// expansion pass.
    hover_expanded: HashSet<Handle>,
    /// All entities related to the constraint indicator currently under the cursor.
    constraint_hover_highlights: HashSet<Handle>,
    /// Entities a selection box still being drawn would catch on release
    /// (SELECTIONPREVIEW), expanded to their selectable groups.
    box_hover_highlights: HashSet<Handle>,
    /// Sub-entity references related to that indicator. Polyline segments are
    /// drawn separately so hovering one constraint does not light the whole chain.
    constraint_hover_refs: Vec<crate::scene::parametric_constraints::ParametricRef>,
    constraint_hover_wires: Vec<WireModel>,
    /// The sources of the selected following lines, and their halo.
    followed_sources: Vec<(document::types::Vector3, document::types::Vector3)>,
    followed_source_wires: Vec<WireModel>,
    /// Dynamic UCS: the outline of the planar solid face a first point
    /// would align the UCS to, with the solid and face it outlines.
    ducs_face: Option<(Handle, u32)>,
    ducs_face_wires: Vec<WireModel>,
    /// The face or edge of a solid a Ctrl+click would pick, and its halo.
    part_hover: Option<(Handle, u32)>,
    /// The state of the drawing `part_hover_wires` was made in.
    part_hover_epoch: u64,
    part_hover_wires: Vec<WireModel>,
    /// SOLIDEDIT: the outlines of the faces picked so far, and the key of
    /// the picks they were built from.
    picked_face_key: u64,
    pub picked_face_wires: Vec<WireModel>,
    /// Control nets shown by CVSHOW, by surface.
    cv_net_wires: HashMap<Handle, Vec<WireModel>>,
    /// Incremented when only the *hover / box-preview / constraint / filter*
    /// highlight set changes, with no change to the committed selection.
    /// The xray overlay splits its caches on the two generations: a rollover
    /// or marquee tick rebuilds only the hover half, never the committed
    /// selection's GPU buffers (which are sized by the whole selection).
    pub hover_generation: u64,
}

impl Highlights {
    fn new() -> Self {
        Self {
            count_display: None,
            hover_highlight: None,
            hover_expanded: HashSet::default(),
            constraint_hover_highlights: HashSet::default(),
            box_hover_highlights: HashSet::default(),
            constraint_hover_refs: Vec::new(),
            constraint_hover_wires: Vec::new(),
            followed_sources: Vec::new(),
            followed_source_wires: Vec::new(),
            ducs_face: None,
            ducs_face_wires: Vec::new(),
            part_hover: None,
            part_hover_epoch: 0,
            part_hover_wires: Vec::new(),
            picked_face_key: 0,
            picked_face_wires: Vec::new(),
            cv_net_wires: HashMap::default(),
            hover_generation: 0,
        }
    }
}


/// How the drawing is looked at: the camera and the previous view, the model
/// space tiles and panes, the view cube, the last frame's aspect and scale,
/// navigation timing and the background colours.
pub struct ViewState {
    pub camera: Rc<RefCell<Camera>>,
    /// The views before and after this one, for ZOOM Previous and ZOOM Next.
    /// Not part of the drawing history.
    history: view_history::ViewHistory,
    /// Model-space tiled viewport layout. One full-window tile by default;
    /// the split buttons / VPORTS subdivide the active tile.
    pub model_tiles: RefCell<Vec<ModelTile>>,
    /// Index of the active model tile (camera input + overlays target it).
    pub active_model_tile: std::cell::Cell<usize>,
    /// pane_grid layout tree for the Model tab — the source of truth for the
    /// tile split layout, resize and focus. `model_tiles` (the renderer's
    /// per-pane data: camera / render-mode / grid) is kept in lock-step with
    /// it, and its rects are derived from the pane regions. Each pane's value
    /// is the index of its backing `ModelTile`. Paper layout is unaffected.
    /// Plain field (not a `RefCell`) so the view can borrow it for the
    /// `PaneGrid` widget's lifetime; mutated through `&mut Scene` in update.
    pub model_panes: iced::widget::pane_grid::State<usize>,
    /// The drawing's own views while a window shows its views instead.
    aside: Option<views_aside::ViewsAside>,
    /// Natural width of the Model viewport control bar. `DensitySwap` updates
    /// it during layout; every pane-grid geometry calculation reads it on the
    /// next frame so a pane cannot become narrower than its controls.
    model_pane_min_px: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// UCS→world rotation for the ViewCube, kept in sync with the tab's active
    /// UCS by `DocumentTab::sync_ucs_to_scene`. Identity = WCS. Applied only in
    /// model space so the cube's faces follow the user's coordinate system.
    pub viewcube_ucs: glam::Mat4,
    /// Custom model-space background fill color for Wipeout entities.
    /// Set from the active tab's `bg_color`; defaults to dark grey.
    pub bg_color: [f32; 4],
    /// Custom paper-space background fill color for Wipeout entities.
    pub paper_bg_color: [f32; 4],
    /// The desk around a layout's sheet (Options › Display).
    pub desk_bg_color: [f32; 4],
    /// Last viewport aspect ratio captured by the render pipeline. Used by
    /// `view_world_aabb` to compute the world-space view rect on demand.
    last_render_aspect: std::cell::Cell<f32>,
    /// World units that map to one screen pixel at the current camera +
    /// viewport size, captured each render. Drives the LOD pixel-size cull
    /// in expand_insert / tessellate_entity. 0 means "not yet set" — culling
    /// falls back to None.
    last_world_per_pixel: std::cell::Cell<f32>,
    /// Display scale factor (`viewport.scale_factor()`, stored as `f32` bits)
    /// captured by the GPU renderer so rasterized OLE/underlay textures match
    /// physical framebuffer pixels on HiDPI/Retina displays.
    last_display_scale: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// Width over height of the view last drawn.
    last_view_aspect: std::cell::Cell<f32>,
    /// ViewCube hover region (0..25, face/edge/corner index), driven by the
    /// `CursorMoved` message that the cube hit-area overlay publishes. Lives
    /// here so the unified render path can read it for the active viewport
    /// without depending on the shader widget's internal `Program::State`
    /// (which can miss events under overlapping overlays).
    pub viewcube_hover: std::cell::Cell<Option<usize>>,
    /// The cube's opacity this frame: 1 while the cursor is over the
    /// navigation corner, else NAVVCUBEOPACITY.
    pub viewcube_opacity: std::cell::Cell<f32>,
    /// NAVVCUBEORIENT 0: the cube keeps to the world whatever the UCS is.
    pub viewcube_on_world: std::cell::Cell<bool>,
    /// Interaction-LOD state: `camera_generation` seen on the previous frame and
    /// the wall time it last changed. Used to detect "the view is actively being
    /// panned / zoomed / orbited" so the expensive per-pixel hatch pass can be
    /// suppressed while moving and rendered once on settle (held by the
    /// scene-render cache). See [`Scene::navigating_lod`].
    nav_last_gen: std::cell::Cell<u64>,
    nav_changed_at: std::cell::Cell<Option<iced::time::Instant>>,
    plan_preview_at: std::cell::Cell<Option<iced::time::Instant>>,
    /// A picture is being built, off the screen. It has no later frame to catch
    /// up on a move that just ended, so it is of a view at rest.
    picture: std::cell::Cell<bool>,
    /// The geometry epoch last seen and when it changed: see
    /// [`Scene::geometry_settling`].
    geometry_seen: std::cell::Cell<(u64, Option<iced::time::Instant>)>,
    /// Latest pan / zoom / rotate event waiting for the renderer. Present only
    /// while PERF tracing is enabled; consumed by the active shader primitive.
    nav_perf_pending: std::cell::Cell<Option<NavPerfSample>>,
    /// A floating pallet over the model view (x, y, width, height in the
    /// view's own pixels): zooms that frame something frame it in the part
    /// of the view it leaves free.
    pub fit_cover: std::cell::Cell<Option<[f32; 4]>>,
}

impl ViewState {
    fn new() -> Self {
        Self {
            camera: Rc::new(RefCell::new(Camera::default())),
            history: Default::default(),
            model_tiles: RefCell::new(vec![ModelTile {
                rect: iced::Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: 1.0,
                    height: 1.0,
                },
                camera: Camera::default(),
                render_mode: document::entities::ViewportRenderMode::Wireframe2D,
                grid_on: false,
                snap_on: false,
                spacing: ViewSpacing::default(),
                plan_lock: PlanLock::default(),
                hidden_clouds: Default::default(),
                cloud_look: Default::default(),
                geo_map: live_map::GeoMapMode::OFF,
            }]),
            active_model_tile: std::cell::Cell::new(0),
            // One pane mapped to tile 0 — matches the single default tile above.
            model_panes: iced::widget::pane_grid::State::new(0).0,
            aside: None,
            model_pane_min_px: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0)),
            viewcube_ucs: glam::Mat4::IDENTITY,
            bg_color: [33.0 / 255.0, 40.0 / 255.0, 48.0 / 255.0, 1.0],
            paper_bg_color: [1.0, 1.0, 1.0, 1.0],
            desk_bg_color: PAPER_DESK_COLOR,
            last_render_aspect: std::cell::Cell::new(16.0 / 9.0),
            last_world_per_pixel: std::cell::Cell::new(0.0),
            last_display_scale: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(
                0.0_f32.to_bits(),
            )),
            last_view_aspect: std::cell::Cell::new(0.0),
            viewcube_hover: std::cell::Cell::new(None),
            // NAVVCUBEOPACITY default until the first cursor move.
            viewcube_opacity: std::cell::Cell::new(0.5),
            viewcube_on_world: std::cell::Cell::new(false),
            nav_last_gen: std::cell::Cell::new(0),
            nav_changed_at: std::cell::Cell::new(None),
            plan_preview_at: std::cell::Cell::new(None),
            picture: std::cell::Cell::new(false),
            geometry_seen: std::cell::Cell::new((0, None)),
            nav_perf_pending: std::cell::Cell::new(None),
            fit_cover: std::cell::Cell::new(None),
        }
    }
}


/// What commands and tools show before they change the drawing: the
/// preview wires, hatches and text, the interim wire, and the entities a
/// preview hides.
pub struct Previews {
    /// Entity handles temporarily removed from the base render while an
    /// interactive grip preview draws their live replacement.
    /// Separate from object isolation so a grip can never activate the
    /// isolation status or be captured in its undo state.
    pub preview_hidden: HashSet<Handle>,
    /// Source handles replaced by an active command preview. Kept separate
    /// from grip state so either interaction can clean up only its own hides.
    command_preview_hidden: HashSet<Handle>,
    /// Objects a selection filter would find, shown before it is applied.
    filter_preview_highlights: HashSet<Handle>,
    /// Objects the running command points out, e.g. the members of the
    /// group GROUPEDIT is editing.
    command_highlights: HashSet<Handle>,
    /// In-progress preview wires while a command is active (rubber-band + object ghosts).
    pub preview_wires: Vec<WireModel>,
    /// Candidate wireframes produced by editable solid-history grips. The
    /// resident body remains untouched until the grip is committed.
    solid_history_preview_wires: HashMap<Handle, Vec<WireModel>>,
    /// Live hatch fill used by interactive edits such as dragging the pattern
    /// origin grip. Kept separate from the resident hatch set so moving one
    /// pattern never re-uploads every hatch in a large drawing.
    pub preview_hatches: Arc<Vec<HatchModel>>,
    /// In-progress preview SDF glyph quads (grip drag / command preview). Rides
    /// a per-frame GPU buffer separate from the epoch-cached base text so the
    /// dragged text stays visible while it's hidden from the base set (#316).
    pub preview_text: Vec<crate::scene::pipeline::text_gpu::TextVertex>,
    /// Committed-segment wire drawn during multi-point commands (normal colour).
    pub interim_wire: Option<WireModel>,
    /// Temporary graphics a tool leaves on the drawing (the Traverse
    /// Editor's labels): drawn until REGEN or the tool clears them, never
    /// part of the drawing.
    pub temp_graphics: Vec<WireModel>,
    /// Earlier temporary graphics a tool left behind (not erased when it
    /// moved on); REGEN clears them.
    pub kept_temp_graphics: Vec<WireModel>,
    /// A plugin's staged provisional overlays (API v52, stage S09): drawn
    /// until the staging plugin discards them or the host tears them down,
    /// never part of the drawing and never cleared by REGEN or by a tool's
    /// own temporary graphics.
    pub plugin_overlays: Vec<WireModel>,
}

impl Previews {
    fn new() -> Self {
        Self {
            preview_hidden: HashSet::default(),
            command_preview_hidden: HashSet::default(),
            filter_preview_highlights: HashSet::default(),
            command_highlights: HashSet::default(),
            preview_wires: vec![],
            solid_history_preview_wires: HashMap::default(),
            preview_hatches: Arc::new(Vec::new()),
            preview_text: vec![],
            interim_wire: None,
            temp_graphics: vec![],
            kept_temp_graphics: vec![],
            plugin_overlays: vec![],
        }
    }
}


/// Keep the allocations behind the two pointer keys reserved without
/// extending the lifetime of the input vectors or their geometry.
struct StyledHatches {
    _source: std::sync::Weak<Vec<HatchModel>>,
    _fills: Option<std::sync::Weak<Vec<HatchModel>>>,
    models: Arc<Vec<HatchModel>>,
}

/// What the renderer and the pickers derive from the drawing and keep
/// between frames: tessellated wires, hatches, images and meshes per space,
/// the paper-space renders, the interaction indexes and the name lists.
/// None of it is saved; every entry is keyed by the epochs it was built for.
pub struct RenderCaches {
    selection_types: RefCell<Option<selection::SelectionTypes>>,
    similar_matches: RefCell<Option<selection::SimilarMatches>>,
    /// Extra scale representations for highlighted annotative entities. These
    /// stay outside the resident wire set so rollover and selection never
    /// invalidate normal geometry, picking, or snapping caches.
    annotation_highlight_cache: RefCell<HashMap<u64, Arc<Vec<WireModel>>>>,
    // The selected part is independent of box/rollover hover changes.
    annotation_selected_cache: RefCell<HashMap<u64, AnnotationSelectedEntry>>,
    /// File-open-prepared index for non-graphical semantic object lookups.
    pub object_data_cache: crate::entities::object_data::ObjectDataCache,
    /// Native AcDbLight/Sun inputs, separated by rendered block and viewport
    /// frozen-layer signature. Invalidated only when a light entity changes;
    /// ordinary geometry edits never rescan the drawing's lights.
    lighting_cache: RefCell<HashMap<(Handle, u64), Vec<SceneLight>>>,
    constraint_status_cache: RefCell<parametric_solve::status::Cache>,
    /// Cached scoped document and last evaluated parameter preview for the
    /// active dynamic block grip drag.
    dynamic_preview_cache: Option<preview::block_parameter::DynamicPreviewCache>,
    /// Cached fingerprint of `selected`, recomputed lazily after mutations.
    #[cfg(any(test, not(target_arch = "wasm32")))]
    selection_fingerprint_cache: u64,
    /// Shared wire + segment broad phase for snapping, hover, click/cycling and
    /// area selection. The source pointer is part of the key because a camera
    /// cull can replace the wire Arc without changing `geometry_epoch`.
    interaction_index_cache: RefCell<
        Vec<(
            u64,
            usize,
            std::sync::Weak<Vec<WireModel>>,
            Arc<crate::scene::pick::interaction_index::InteractionIndex>,
        )>,
    >,
    /// Large resident interaction index kept as an immutable base across small
    /// entity edits. Geometry-journal handles form a tombstone/delta overlay;
    /// the exact index is rebuilt only after the overlay grows too large.
    interaction_base_index_cache: RefCell<
        Option<(
            u64,
            u64,
            Arc<crate::scene::pick::interaction_index::InteractionIndex>,
        )>,
    >,
    /// Index of only the live handles changed since the immutable interaction
    /// base. Reused across pointer events so a large unchanged block is never
    /// re-indexed merely because one top-level entity was added or removed.
    interaction_overlay_index_cache: RefCell<Option<Arc<InteractionOverlayIndex>>>,
    /// Auxiliary broad phase for hatch-only objects, by interaction space
    /// (`interaction_fill_space_key`), newest last: an entered viewport keeps
    /// its own beside the model's.
    interaction_handle_index_cache: RefCell<
        Vec<(u64, u64, Arc<crate::scene::pick::interaction_index::InteractionHandleIndex>)>,
    >,
    /// Index built from every SortEntitiesTable in the document.
    /// Maps block_handle → (entity_handle.value() → sort_handle.value()).
    /// Replaces the O(objects) linear scan inside `wires_for_block()` with an O(1) lookup.
    sort_cache: RefCell<Option<(u64, HashMap<Handle, HashMap<u64, u64>>)>>,
    /// Per-entity stable draw-order depth keyed by entity handle. Initial order
    /// is assigned sparse integer labels; Add/Delete never renormalizes existing
    /// siblings, so a structural edit updates only the changed entity's GPU
    /// constants. `[depth, half]` retains a fixed child sub-range for block
    /// composition. Full sort/layout/block changes rebuild the labels.
    draw_depth_cache: RefCell<Option<DrawDepthCache>>,
    /// [`Scene::block_solid_snaps`] for one geometry epoch.
    block_solid_snaps_cache: RefCell<Option<(u64, Arc<BlockSolidSnaps>)>>,
    /// Cached hatch fill models, keyed by target block and geometry_epoch. View culling
    /// is handled at draw time via `hatch_skip_flags` in the pipeline,
    /// not at build time — that lets the GPU buffer stay stable across
    /// pan/zoom while still skipping out-of-view hatches.
    /// Keyed by geometry and selection in paper space. Model-space selection
    /// tint is drawn through the small live overlay so selecting one hatch
    /// does not rebuild and re-upload every resident hatch.
    hatch_cache: RefCell<HashMap<(Handle, String), (u64, u64, Arc<Vec<HatchModel>>)>>,
    /// The selected fills for the halo mask, keyed independently from the
    /// resident hatch set.
    selected_hatch_overlay_cache: RefCell<Option<(u64, u64, Arc<Vec<HatchModel>>)>>,
    /// `(selection_generation, geometry_epoch, selected count, fill count)` →
    /// (selected fill signature, any table selected). Every view build asks;
    /// a select-all would walk the whole selection each frame.
    selection_summary: std::cell::Cell<Option<((u64, u64, usize, usize), (u64, bool))>>,
    /// Cached wipeout fill models, keyed by target block and geometry_epoch. Same
    /// reasoning as `hatch_cache`.
    /// The last part is [`Scene::paper_mask_sig`].
    wipeout_cache: RefCell<HashMap<(Handle, String, u64), (u64, Arc<Vec<HatchModel>>)>>,
    /// Cached image models, keyed by target block and geometry_epoch. No camera
    /// key needed here.
    image_cache: RefCell<HashMap<Handle, (u64, Arc<Vec<ImageModel>>)>>,
    /// The root entities of a block an image or fill walk visits
    /// (`content_walk_targets`), with the geometry epoch and entity count they
    /// were found at.
    content_walk_targets: RefCell<HashMap<Handle, (u64, usize, WalkTargets)>>,
    /// Cached mesh models, keyed by target block and geometry_epoch.
    mesh_cache: RefCell<HashMap<(Handle, String), (u64, Arc<MeshList>)>>,
    /// Picking mesh source for a non-model active space, keyed by geometry epoch
    /// and interaction block. Model/MSPACE reuse `mesh_cache` directly.
    interaction_mesh_cache: RefCell<Option<(u64, u64, Arc<MeshList>)>>,
    /// The bodies of architectural objects, and the mesh lists with them.
    arch_bodies: RefCell<arch_bodies::ArchBodies>,
    /// Direct handle → expanded mesh-set indices for the current renderer mesh
    /// source. Block instances may contribute several sets under one Insert
    /// handle. The weak source guard prevents stale pointer reuse.
    #[allow(clippy::type_complexity)]
    mesh_pick_lookup_cache: RefCell<
        Option<(
            usize,
            std::sync::Weak<MeshList>,
            Arc<HashMap<Handle, Vec<u32>>>,
        )>,
    >,
    /// The box around the vertices of each mesh the current renderer mesh
    /// source draws, by the mesh's address: the references of a block share
    /// one. The box and lasso tests tell the solids clear of a selection from
    /// it. Guarded by the weak source like the lookup above.
    #[allow(clippy::type_complexity)]
    mesh_pick_boxes_cache: RefCell<
        Option<(
            usize,
            std::sync::Weak<MeshList>,
            Arc<rustc_hash::FxHashMap<usize, [glam::DVec3; 2]>>,
        )>,
    >,
    /// Per-viewport (VP-frozen-layer) filtered fill / image / mesh sets, keyed by
    /// the order-independent signature of the viewport's frozen-layer set. A
    /// content viewport that freezes layers must hide their hatches, 2-D solids,
    /// images/OLE and 3-D solids too — not just wires — so these hold the
    /// filtered variants. Viewports sharing a frozen set share one entry (like
    /// the resident wire set). Empty for a viewport with no frozen layers (it
    /// reuses the unfiltered `*_arc` sets directly).
    frozen_hatch_cache: RefCell<HashMap<(Handle, String, u64), (u64, u64, Arc<Vec<HatchModel>>)>>,
    frozen_wipeout_cache: RefCell<HashMap<(Handle, String, u64), (u64, Arc<Vec<HatchModel>>)>>,
    frozen_image_cache: RefCell<HashMap<(Handle, u64), (u64, Arc<Vec<ImageModel>>)>>,
    /// The wires of the views that hide point clouds, by view.
    hidden_cloud_wires: RefCell<HashMap<usize, hidden_clouds::HiddenCloudWires>>,
    /// Point clouds shown by the model content, keyed by target block,
    /// frozen-layer signature, view, the clouds the view hides and its look, per
    /// geometry epoch, points that came for close views and view focus.
    point_cloud_cache: RefCell<
        HashMap<
            (Handle, u64, u64, hidden_clouds::HiddenClouds, u64),
            (
                (u64, u64),
                Option<crate::scene::model::point_cloud::ViewFocus>,
                Arc<crate::scene::model::point_cloud::PointCloudSet>,
            ),
        >,
    >,
    frozen_mesh_cache: RefCell<HashMap<(Handle, String, u64), (u64, Arc<MeshList>)>>,
    /// Viewports that carry layer color/alpha/linetype/lineweight overrides.
    /// Cached per geometry epoch so ordinary viewports can share render data.
    viewport_style_override_cache: RefCell<Option<(u64, HashSet<Handle>)>>,
    /// Model-space INSERTs that carry a view-representation binding, as
    /// `(insert, bound viewport)` pairs, cached for the geometry epoch and
    /// model-space block they were collected for. Every content viewport asks
    /// which references hide inside it on every frame; without this the answer
    /// came from a full document scan per viewport.
    view_rep_reference_cache: RefCell<Option<(u64, Handle, Arc<Vec<(Handle, Handle)>>)>>,
    /// Handles of the drawing's `Scale` objects, keyed by
    /// `(geometry_epoch, scale_epoch, objects.len())`. Paper viewports ask for
    /// their annotation scale several times per frame; a drawing carrying
    /// hundreds of thousands of non-scale objects (GIS object data) paid a
    /// full object-table scan for each ask.
    scale_handle_cache: RefCell<Option<((u64, u64, usize), Arc<Vec<Handle>>)>>,
    /// `document.extension_dictionary_handle(owner)` answers, for the
    /// `(geometry_epoch, objects.len())` they were found at. An owner with no
    /// extension dictionary (most viewports and layouts) sends that lookup
    /// over every object; paper views asked it several times per frame.
    ext_dict_cache: RefCell<((u64, usize), HashMap<Handle, Option<Handle>>)>,
    /// Cached block-instance hatches for hit-testing, keyed by geometry_epoch.
    /// The set is geometry-derived, so a camera move or hover never invalidates
    /// the shared graph result.
    /// Block references' fills by interaction space, newest last (as above).
    insert_hatch_cache: RefCell<Vec<(u64, u64, Arc<HashMap<Handle, Vec<HatchModel>>>)>>,
    // Independent of the active view. A negative result records the size
    // limit so that another viewport does not retry the same allocation.
    hatch_sources: RefCell<Option<(u64, Option<Arc<render_graph::HatchSources>>)>>,
    /// Sheet "dressing" cache over the unified resident set: the paper sheet
    /// drops its own border wire and appends the printable-area guide.
    /// Per-layout `(geometry_epoch, content gen, wires)` — the base is
    /// camera-independent, so paper pan/zoom and Model↔Paper tab switches keep
    /// every already-visited sheet warm.
    paper_sheet_cache: RefCell<HashMap<String, (u64, u64, WireSet)>>,
    /// Layout viewport handles, collected from the owning block record once per
    /// geometry epoch. Avoids walking every document entity on every Paper
    /// pan/zoom frame just to rediscover the same handful of viewports.
    paper_viewport_cache: RefCell<HashMap<String, PaperViewportCache>>,
    /// Stable Paper sheet fill/image sources. Without this cache every camera
    /// movement scanned the whole document for wipeouts and recreated the same
    /// Arcs, making Paper frame construction CPU-bound on large drawings.
    paper_sheet_render_cache: RefCell<HashMap<String, PaperSheetRenderCache>>,
    /// The sheet's models split at the first content viewport's draw order.
    paper_sheet_split_cache: RefCell<paper::SheetSplitCache>,
    styled_wire_cache: RefCell<HashMap<(u64, String), (u64, Arc<Vec<WireModel>>)>>,
    styled_hatch_cache: RefCell<HashMap<(u64, usize, usize, String, u32), StyledHatches>>,
    styled_wire_fill_cache: RefCell<HashMap<(u64, String, u32, u64), Arc<Vec<HatchModel>>>>,
    /// Per-viewport projected wire cache for paper-space content viewports.
    /// Stores projected + clipped wires in paper-space coordinates.
    /// Maps vp_handle → (geometry_epoch, Vec<WireModel>).
    paper_projected_cache: RefCell<HashMap<Handle, (u64, Vec<WireModel>)>>,
    /// Cached model-space bounding box, keyed by geometry_epoch.
    /// Avoids re-tessellating all entities on every ZOOM E / auto-fit call.
    model_extents_cache: RefCell<Option<(u64, Option<(glam::DVec3, glam::DVec3)>)>>,
    /// Objects edited since the dependency index was built
    /// ([`Scene::note_dependency_changes`]).
    dependency_dirty: RefCell<HashSet<Handle>>,
    /// Per-entity bounds of the model's resident wires, patched from the
    /// geometry journal so an edit refolds only the entities it touched.
    model_wire_extents: RefCell<Option<camera_ops::WireExtents>>,
    /// Bounds of model space's meshes, rasters and fills, and the geometry
    /// epoch they were last confirmed at ([`Scene::kept_model_nonwire_bounds`]).
    model_nonwire_bounds: RefCell<Option<(u64, Option<(glam::DVec3, glam::DVec3)>)>>,
    /// Memoised [`Scene::model_space_block_handle`] answer, keyed by the
    /// structural state it is derived from: the geometry epoch (a coarse
    /// structural change can replace the whole document), the layout epoch
    /// (Layout objects inserted/removed/renamed/reordered) and the object
    /// count (a direct `document.objects` insert/remove). The scene asks for
    /// the handle from 18 call sites, several per frame, and the DWG lookup
    /// walks every object until it finds the "Model" layout.
    model_space_block_cache: std::cell::Cell<Option<(u64, u64, usize, Handle)>>,
    /// Reverse map: entity_handle → block_record_handle, built from entity_handles lists.
    /// Keyed by geometry_epoch. Eliminates the O(B) fallback scan in belongs_to_visible_block.
    entity_block_map_cache: RefCell<Option<(u64, HashMap<Handle, Handle>)>>,
    /// Candidate handles per block, in document order and keyed by geometry epoch.
    block_members_cache: RefCell<Option<BlockMembers>>,
    leaders_by_annotation_cache: RefCell<Option<(u64, HashMap<Handle, Vec<Handle>>)>>,
    /// Insert/Viewport/Block/BlockEnd handles omitted by the spatial index.
    unindexable_cache: RefCell<Option<(u64, Vec<Handle>)>>,
    /// The object types of the current layout, kept by entity so every
    /// edit (not only an add) updates them from the change journal.
    layout_type_names_cache: RefCell<Option<selection::LayoutTypeNames>>,
    layout_names_cache: RefCell<Option<(u64, std::sync::Arc<Vec<String>>)>>,
    /// VPAREAS: the area of each layout viewport, by geometry and layout epoch.
    viewport_areas_cache: RefCell<Option<viewport_areas::AreasCache>>,
    /// VPAREAS: the areas as overlay wires, with the same key.
    viewport_area_wires_cache: RefCell<Option<viewport_areas::AreaWiresCache>>,
    scale_picker_cache: RefCell<
        Option<(
            u64,
            f64,
            Option<bool>,
            String,
            std::sync::Arc<Vec<(String, f32, f64)>>,
        )>,
    >,
    ucs_names_cache: RefCell<Option<(u64, std::sync::Arc<[String]>)>>,
    /// Reverse dependencies from layer/style/block definitions to the top-level
    /// entities whose resident wire runs actually change. Kept independent from
    /// `geometry_epoch`: a layer colour toggle can reuse the index, invalidate
    /// only its dependants, and avoid a whole-document scan on every toggle.
    dependency_index_cache: RefCell<Option<Arc<SceneDependencyIndex>>>,
    /// Boundary source → associative hatch handles. Source edits reuse this
    /// index instead of scanning the document during every drag step.
    associative_hatch_source_cache: RefCell<Option<HashMap<Handle, Vec<Handle>>>>,
    /// Centre-mark source → carrier lines. See
    /// [`Self::associative_centerline_source_cache`].
    associative_centermark_source_cache: RefCell<Option<HashMap<Handle, Vec<Handle>>>>,
    /// Whether the current space holds objects the drawing saves as invisible,
    /// keyed by `(geometry_epoch, space block)`. Read every frame by the
    /// isolation menus, so the entity scan runs once per edit, not per frame.
    persisted_hidden_cache: std::cell::Cell<Option<(u64, Handle, bool)>>,
    /// Cached resolved document render environment (fog and background image), keyed by (geometry_epoch, document.objects.len()).
    document_render_env_cache: RefCell<
        Option<(
            u64,
            usize,
            crate::scene::view::render::CachedDocumentRenderEnvironment,
        )>,
    >,
    /// Memoised constraint-glyph placements for the latest [`GlyphKey`](parametric_constraints::GlyphKey)
    /// (Task 3; overlay/hit consumers adopt it in Task 4). Single-slot memo:
    /// within one frame view + hit-test + dwell + click share the key (hits),
    /// camera motion misses once per frame by design, and edits just miss on
    /// the stale entry — no leak possible. `RefCell` + `Arc` shape mirrors
    /// `layout_names_cache`; a missed constraint bump serves stale glyphs, so
    /// every set mutation must bump `constraints_epoch`.
    glyph_cache: RefCell<
        Option<(
            parametric_constraints::GlyphKey,
            Arc<[parametric_constraints::GlyphEntry]>,
        )>,
    >,
    /// Tessellated block definitions in block-local coords, keyed by render
    /// background and block epoch. Model and Paper adapt black/white colours
    /// differently; retaining both variants prevents a full block rebuild on
    /// every layout-tab switch.
    block_defn_cache: RefCell<HashMap<u64, (u64, Arc<cache::block_cache::BlockCache>)>>,
    model_layer_restore: RefCell<Option<layer_restore::ModelLayerRestore>>,
    /// Spatial index + always-emit list for top-level entities
    /// (Phase 2.1). Lazily rebuilt by `entity_index()` on
    /// `geometry_epoch` change. See `EntityIndex` for what each side
    /// holds and why both are needed.
    entity_index_cache: RefCell<Option<(u64, EntityIndex)>>,
    /// Memoized Face3D split and source face slots of a resident wire set, keyed by its
    /// [`WIRE_CONTENT_GEN`] id. `split_face3d_wires` is an O(N) per-wire
    /// handle lookup + clone that otherwise re-runs every frame. A map, not a
    /// slot: a paper frame walks several sources (sheet + viewports).
    ///
    /// `None` for the second element means "no Face3D wire in this set — use
    /// the base set itself". The base `Arc` is deliberately NOT stored here:
    /// `try_resident_patch` can only move a resident set out for an
    /// incremental patch while its `Arc` is uniquely held, so pinning it in
    /// this cache would silently force a full rebuild on every edit (#358).
    #[allow(clippy::type_complexity)]
    split_cache: RefCell<HashMap<u64, FaceWireSplit>>,
    /// The shared base without its walked complex linetypes, which each view
    /// draws at its own scale: `(base content, faces split off, the cut set)`,
    /// the set `None` when the base walks none.
    base_walk_cut: RefCell<Option<(u64, bool, Option<Arc<Vec<WireModel>>>)>>,
    /// Only weak references so an idle viewport cannot keep a raster alive.
    plan_images: RefCell<HashMap<u64, view::render::PlanImages>>,
    /// Each view's overlay over the shared base (`ViewArenaBase`), by
    /// source and, for large plans, viewport. A small pan reuses the upload.
    pub(in crate::scene) overlay_cache:
        RefCell<HashMap<(u64, Option<u64>), view::render::CachedOverlay>>,
    /// The active model's REFEDIT partition, shared by its plan tiles.
    refedit_base: RefCell<Option<view::render::RefeditBase>>,
    refedit_placements: cache::block_cache::refedit::Placements,
    /// [`Scene::frozen_view_hidden`], by frozen-set signature and the
    /// dependency index it was read from.
    #[allow(clippy::type_complexity)]
    frozen_view_hidden: RefCell<
        HashMap<
            u64,
            (
                std::sync::Weak<SceneDependencyIndex>,
                Arc<rustc_hash::FxHashSet<Handle>>,
                Arc<rustc_hash::FxHashSet<Handle>>,
            ),
        >,
    >,
    /// One unrestricted block-stub expansion, kept so repeated whole-set
    /// snap/pick queries over the same wires do not redo it. Keyed by the
    /// source wire set's identity and `geometry_epoch`.
    ///
    /// Measured need: on a paper-space viewport the resident-identity gate in
    /// `interaction_candidates_near_impl` fails, so every pointer move took
    /// the unindexed path and re-expanded the same 47 353 wires into the same
    /// 202 830 at ~75 ms. 355 such moves in one recorded session.
    ///
    /// The source is held weakly, not by address: a dropped `Arc` can be
    /// replaced at the same address within one epoch, and a bare pointer
    /// compare would then hand back another set's expansion.
    stub_expansion_cache: RefCell<
        Option<(
            std::sync::Weak<Vec<WireModel>>,
            u64,
            u64,
            Arc<Vec<WireModel>>,
        )>,
    >,
    /// The latest filtered wire set per viewport. Keep the source weak so
    /// geometry changes can still patch a resident set in place.
    viewport_frozen_member_cache: RefCell<HashMap<Handle, ViewportFrozenWires>>,
    /// Tables taken from others for display ([`Scene::derived_points`]).
    derived_points: RefCell<Vec<DerivedPoints>>,
}

/// The content of a table and the name of a change made to it, and the table
/// the change gave: `None` when it left the points as they are.
type DerivedPoints = ((u64, u64), Option<Arc<point_table::PointTable>>);

#[derive(Clone)]
struct ViewportFrozenWires {
    signature: u64,
    source: std::sync::Weak<Vec<WireModel>>,
    shown: Option<Arc<Vec<WireModel>>>,
    /// Content id of the source set `shown` was taken from: the base an
    /// edit's patch must start at for `shown` to be patched instead of copied.
    source_gen: u64,
    /// Each object's run in `shown`, and where the trailing synthesized
    /// markers start; `None` until measured.
    layout: Option<FrozenWiresLayout>,
}

#[derive(Clone, Default)]
struct FrozenWiresLayout {
    ranges: slot_table::RunRanges,
    marker_start: usize,
    blanks: usize,
}

impl RenderCaches {
    fn new() -> Self {
        Self {
            selection_types: RefCell::new(None),
            similar_matches: RefCell::new(None),
            annotation_highlight_cache: RefCell::new(HashMap::default()),
            annotation_selected_cache: RefCell::new(HashMap::default()),
            object_data_cache: crate::entities::object_data::ObjectDataCache::default(),
            lighting_cache: RefCell::new(HashMap::default()),
            dynamic_preview_cache: None,
            #[cfg(any(test, not(target_arch = "wasm32")))]
            selection_fingerprint_cache: 0,
            interaction_index_cache: RefCell::new(Vec::new()),
            interaction_base_index_cache: RefCell::new(None),
            interaction_overlay_index_cache: RefCell::new(None),
            interaction_handle_index_cache: RefCell::new(Vec::new()),
            sort_cache: RefCell::new(None),
            draw_depth_cache: RefCell::new(None),
            block_solid_snaps_cache: RefCell::new(None),
            hatch_cache: RefCell::new(HashMap::default()),
            selected_hatch_overlay_cache: RefCell::new(None),
            selection_summary: std::cell::Cell::new(None),
            wipeout_cache: RefCell::new(HashMap::default()),
            image_cache: RefCell::new(HashMap::default()),
            content_walk_targets: RefCell::new(HashMap::default()),
            mesh_cache: RefCell::new(HashMap::default()),
            interaction_mesh_cache: RefCell::new(None),
            arch_bodies: RefCell::default(),
            mesh_pick_lookup_cache: RefCell::new(None),
            mesh_pick_boxes_cache: RefCell::new(None),
            frozen_hatch_cache: RefCell::new(HashMap::default()),
            frozen_wipeout_cache: RefCell::new(HashMap::default()),
            frozen_image_cache: RefCell::new(HashMap::default()),
            hidden_cloud_wires: RefCell::new(HashMap::default()),
            point_cloud_cache: RefCell::new(HashMap::default()),
            frozen_mesh_cache: RefCell::new(HashMap::default()),
            viewport_style_override_cache: RefCell::new(None),
            view_rep_reference_cache: RefCell::new(None),
            scale_handle_cache: RefCell::new(None),
            ext_dict_cache: RefCell::new(((u64::MAX, 0), HashMap::default())),
            insert_hatch_cache: RefCell::new(Vec::new()),
            hatch_sources: RefCell::new(None),
            paper_sheet_cache: RefCell::new(HashMap::default()),
            paper_viewport_cache: RefCell::new(HashMap::default()),
            paper_sheet_render_cache: RefCell::new(HashMap::default()),
            paper_sheet_split_cache: RefCell::new(paper::SheetSplitCache::default()),
            styled_wire_cache: RefCell::new(HashMap::default()),
            styled_hatch_cache: RefCell::new(HashMap::default()),
            styled_wire_fill_cache: RefCell::new(HashMap::default()),
            paper_projected_cache: RefCell::new(HashMap::default()),
            constraint_status_cache: Default::default(),
            model_extents_cache: RefCell::new(None),
            dependency_dirty: RefCell::new(HashSet::default()),
            model_wire_extents: RefCell::new(None),
            model_nonwire_bounds: RefCell::new(None),
            model_space_block_cache: std::cell::Cell::new(None),
            entity_block_map_cache: RefCell::new(None),
            block_members_cache: RefCell::new(None),
            leaders_by_annotation_cache: RefCell::new(None),
            unindexable_cache: RefCell::new(None),
            layout_type_names_cache: RefCell::new(None),
            layout_names_cache: RefCell::new(None),
            viewport_areas_cache: RefCell::new(None),
            viewport_area_wires_cache: RefCell::new(None),
            scale_picker_cache: RefCell::new(None),
            ucs_names_cache: RefCell::new(None),
            dependency_index_cache: RefCell::new(None),
            associative_hatch_source_cache: RefCell::new(None),
            associative_centermark_source_cache: RefCell::new(None),
            glyph_cache: RefCell::new(None),
            persisted_hidden_cache: std::cell::Cell::new(None),
            document_render_env_cache: RefCell::new(None),
            block_defn_cache: RefCell::new(HashMap::default()),
            model_layer_restore: RefCell::new(None),
            entity_index_cache: RefCell::new(None),
            split_cache: RefCell::new(HashMap::default()),
            base_walk_cut: RefCell::new(None),
            plan_images: RefCell::new(HashMap::default()),
            overlay_cache: RefCell::new(HashMap::default()),
            refedit_base: RefCell::new(None),
            refedit_placements: None,
            frozen_view_hidden: RefCell::new(HashMap::default()),
            stub_expansion_cache: RefCell::new(None),
            viewport_frozen_member_cache: RefCell::new(HashMap::default()),
            derived_points: RefCell::new(Vec::new()),
        }
    }
}


fn section_frame(
    data: &document::entities::SectionObjectData,
) -> Option<(glam::DVec3, glam::DVec3, glam::DVec3, glam::DVec3)> {
    let first = data.vertices.first()?;
    let last = data.vertices.last()?;
    let origin = glam::DVec3::new(first.x, first.y, first.z);
    let tangent = (glam::DVec3::new(last.x, last.y, last.z) - origin).try_normalize()?;
    let raw_vertical = glam::DVec3::new(
        data.vertical_direction.x,
        data.vertical_direction.y,
        data.vertical_direction.z,
    );
    let vertical = (raw_vertical - tangent * raw_vertical.dot(tangent)).try_normalize()?;
    let base_view = vertical.cross(tangent).try_normalize()?;
    let viewing = if data.flags & 4 != 0 {
        base_view
    } else {
        -base_view
    };
    Some((origin, tangent, vertical, viewing))
}

/// A section object entity (live or not); see `Scene::active_live_section`.
fn is_section_object(entity: &EntityType) -> bool {
    matches!(
        entity,
        EntityType::Extended(extended)
            if matches!(
                extended.data,
                document::entities::ExtendedEntityData::SectionObject(_)
            )
    )
}

#[cfg(test)]
mod section_hint_tests;

#[derive(Clone)]
struct LiveSection {
    data: document::entities::SectionObjectData,
    slice_depth: Option<f64>,
}

fn section_plane(
    origin: glam::DVec3,
    tangent: glam::DVec3,
    normal: glam::DVec3,
    body_to_world: Option<&document::types::Transform>,
) -> Option<ocs_geom::space::Plane> {
    let Some(transform) = body_to_world else {
        return ocs_geom::space::Plane::orthonormal(
            origin.to_array(),
            tangent.to_array(),
            normal.to_array(),
        );
    };
    let matrix = transform.matrix.m;
    let linear = document::types::Matrix3::from_rows(
        [matrix[0][0], matrix[0][1], matrix[0][2]],
        [matrix[1][0], matrix[1][1], matrix[1][2]],
        [matrix[2][0], matrix[2][1], matrix[2][2]],
    );
    let inverse = linear.inverse()?;
    let translation = document::types::Vector3::new(matrix[0][3], matrix[1][3], matrix[2][3]);
    let origin = inverse
        .transform_point(document::types::Vector3::new(origin.x, origin.y, origin.z) - translation);
    let tangent = inverse.transform_point(document::types::Vector3::new(
        tangent.x, tangent.y, tangent.z,
    ));
    let normal = linear
        .transpose()
        .transform_point(document::types::Vector3::new(normal.x, normal.y, normal.z));
    ocs_geom::space::Plane::orthonormal(
        [origin.x, origin.y, origin.z],
        [tangent.x, tangent.y, tangent.z],
        [normal.x, normal.y, normal.z],
    )
}

fn keep_section_positive(
    body: &ocs_solid::model::Brep,
    plane: ocs_geom::space::Plane,
) -> Result<Option<ocs_solid::model::Brep>, ()> {
    let normal = plane.normal().ok_or(())?;
    // A body wholly on one side, by its box, is decided here: the kernel's
    // slice of a plane that misses the body can hand back the whole body as
    // the front (CLIPBOUNDARY kept bodies beyond its edges, #4373).
    let bounds = ocs_solid::model::aabb(body).ok_or(())?;
    let size = (0..3).map(|axis| bounds.max[axis] - bounds.min[axis]).fold(1.0, f64::max);
    let tolerance = 1e-9 * size;
    let distances: Vec<f64> = (0..8usize)
        .filter_map(|corner| {
            let pick = |axis: usize| if corner >> axis & 1 == 0 { bounds.min[axis] } else { bounds.max[axis] };
            plane.distance_to([pick(0), pick(1), pick(2)])
        })
        .collect();
    if distances.iter().all(|d| *d >= -tolerance) {
        return Ok(Some(body.clone()));
    }
    if distances.iter().all(|d| *d <= tolerance) {
        return Ok(None);
    }
    match ocs_solid::model::slice(body, plane.origin, normal) {
        Ok(Some((_, front))) => Ok(Some(front)),
        Ok(None) => {
            // The plane misses the body, which lies on the side of its centroid (the middle of
            // its box can lie on the other side of a slanting plane).
            let centroid = ocs_solid::model::mass_properties(body).map_err(|_| ())?.centroid;
            Ok((plane.distance_to(centroid).ok_or(())? >= 0.0).then(|| body.clone()))
        }
        Err(_) => Err(()),
    }
}

impl Scene {
    pub fn new() -> Self {
        Self {
            memos: Box::new(DrawingMemos::new()),
            session: Box::new(Session::new()),
            layout_setup: LayoutSetup::new(),
            annotation_edits: AnnotationEdits::new(),
            composite_rebuilds: Default::default(),
            civil_follow: Default::default(),
            view_marks: Default::default(),
            block_edit: BlockEdit::new(),
            table_edit: TableEdit::new(),
            raster_refresh: RasterRefresh::new(),
            content_hints: ContentHints::new(),
            tessellation: Box::new(Tessellation::new()),
            epochs: Epochs::new(),
            record_journal: Vec::new(),
            record_journal_limit: RECORD_JOURNAL_ROOM,
            models: Box::new(EntityModels::new()),
            display_settings: DisplaySettings::new(),
            parametrics: Box::new(Parametrics::new()),
            highlights: Box::new(Highlights::new()),
            live_map: Default::default(),
            view_state: Box::new(ViewState::new()),
            previews: Box::new(Previews::new()),
            caches: Box::new(RenderCaches::new()),
            selection: std::sync::Arc::new(std::cell::RefCell::new(SelectionState::default())),
        }
    }

    /// Called by the render pipeline once per frame so camera fit operations
    /// know the active widget's aspect ratio.
    pub fn set_render_aspect(&self, aspect: f32) {
        if aspect.is_finite() && aspect > 0.0 {
            self.view_state.last_render_aspect.set(aspect);
        }
    }

    /// Draws again the surfaces drawn with less detail whose contours the
    /// model view's new scale changes (see `civil::less_detail_step`).
    pub fn refresh_reduced_surfaces(&mut self) {
        // The scale a frame drew at: a camera change is seen before the
        // frame that measures the view's new scale.
        let Some(wpp) = self.world_per_pixel() else { return };
        if self.raster_refresh.surface_view_scale == Some(wpp.to_bits()) {
            return;
        }
        self.raster_refresh.surface_view_scale = Some(wpp.to_bits());
        let wpp = f64::from(wpp);
        crate::entities::civil::set_view_scale(wpp);
        let steps = &mut self.raster_refresh.surface_steps;
        let changed: Vec<(Handle, ChangeKind)> = crate::entities::civil::reduced_surfaces(&self.session.document)
            .into_iter()
            .filter_map(|(handle, data)| {
                let step = crate::entities::civil::less_detail_step(data, wpp).to_bits();
                // A surface not seen yet was drawn at the scale of whatever
                // view came before: draw it again.
                (steps.insert(handle, step) != Some(step)).then_some((handle, ChangeKind::Modified))
            })
            .collect();
        if !changed.is_empty() {
            self.bump_entities_restyled(&changed);
        }
    }

    /// Rasterise the underlays again when the view's scale has moved to
    /// another quarter-octave step and stayed there briefly (not on every
    /// frame of a zoom), and likewise the OLE pictures of the current layout
    /// and the underlays on its sheet.
    pub fn refresh_underlay_resolution(&mut self, now: iced::time::Instant) {
        let generation = self.epochs.camera_generation;
        // The model view of a sheet takes the model's bounds: asked only
        // when some underlay will be drawn again for it.
        #[cfg(not(target_arch = "wasm32"))]
        self.refresh_viewport_rasters(now);
        let model_rasters = self.has_underlays() || self.shared_model_images();
        if let Some((wpp, view)) = model_rasters.then(|| self.model_view_scale()).flatten() {
            let layout = self.session.current_layout.clone();
            if self
                .raster_refresh.underlay_scale
                .settle(wpp, view, &layout, generation, now)
            {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    // With a sheet in view, the pages of the model alone: one
                    // on a sheet follows that sheet's view (below).
                    let mut sheets = HashSet::default();
                    if layout != "Model" {
                        sheets = self.session.layout_block_handles();
                        sheets.remove(&self.model_space_block_handle());
                    }
                    let model = self.model_space_block_handle();
                    self.queue_reseed(|e| {
                        matches!(e, EntityType::Underlay(u)
                            if !sheets.contains(&u.common.owner_handle))
                            || matches!(e, EntityType::RasterImage(img)
                                if layout == "Model" && (img.common.owner_handle.is_null()
                                    || img.common.owner_handle == model))
                    });
                }
                #[cfg(target_arch = "wasm32")]
                self.reseed_underlays();
            }
        }
        if let Some(wpp) = self.layout_world_per_pixel() {
            let view = self.layout_plan_view_rect();
            let layout = self.session.current_layout.clone();
            let sheet_rasters = self.sheet_may_hold_rasters();
            if self.raster_refresh.ole_scale.settle(wpp, view, &layout, generation, now)
                && (self.has_ole_frames() || sheet_rasters)
            {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let sheet = self.current_layout_block_handle();
                    self.queue_reseed(|e| match e {
                        EntityType::Ole2Frame(_) => true,
                        EntityType::Underlay(u) => sheet_rasters && u.common.owner_handle == sheet,
                        EntityType::RasterImage(img) => {
                            sheet_rasters && img.common.owner_handle == sheet
                        }
                        _ => false,
                    });
                }
                #[cfg(target_arch = "wasm32")]
                {
                    if self.has_ole_frames() {
                        self.reseed_ole_frames();
                    }
                    if sheet_rasters {
                        self.reseed_underlays();
                    }
                }
            }
        }
    }

    /// The view has moved to another scale step than the underlay or OLE
    /// rasters were made for, or out of their sharp region (frames are
    /// requested until they are made again).
    pub fn underlay_resolution_stale(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if self.viewport_rasters_stale() {
            return true;
        }
        let underlays = (self.has_underlays() || self.shared_model_images())
            && self.model_view_scale().is_some_and(|(wpp, view)| {
                self.raster_refresh.underlay_scale.stale(wpp, view, &self.session.current_layout)
            });
        underlays
            || ((self.has_ole_frames() || self.sheet_may_hold_rasters())
                && self.layout_world_per_pixel().is_some_and(|wpp| {
                    self.raster_refresh.ole_scale
                        .stale(wpp, self.layout_plan_view_rect(), &self.session.current_layout)
                }))
    }

    // On desktop, floating viewports sample images independently. The
    // synchronous web renderer still uses the shared model view.
    fn shared_model_images(&self) -> bool {
        (self.session.current_layout == "Model" || cfg!(target_arch = "wasm32"))
            && self.has_region_images()
    }

    /// The scale the model is seen at now (model units per physical pixel) and
    /// the plan rectangle of it in sight: those of the model view, or with a
    /// sheet in view those of its viewports. `None` when the model is not in
    /// sight, or before a frame has told the size of the view.
    fn model_view_scale(&self) -> Option<(f32, Option<[f64; 4]>)> {
        match self.world_per_pixel() {
            Some(wpp) => Some((wpp / self.display_scale_factor(), self.plan_view_rect())),
            None => self.sheet_model_view(),
        }
    }

    /// Current display HiDPI scale factor (falls back to global `device_scale`,
    /// or `1.0` in headless/unit-test contexts).
    pub fn display_scale_factor(&self) -> f32 {
        let v = f32::from_bits(
            self.view_state
                .last_display_scale
                .load(std::sync::atomic::Ordering::Relaxed),
        );
        if v.is_finite() && v >= 1.0 {
            return v;
        }
        let global = view::device_scale();
        if global.is_finite() && global >= 1.0 {
            global
        } else {
            1.0
        }
    }

    /// Record the display HiDPI scale factor (`viewport.scale_factor()`).
    pub fn set_display_scale_factor(&self, scale: f32) {
        if scale.is_finite() && scale >= 1.0 {
            self.view_state
                .last_display_scale
                .store(scale.to_bits(), std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Rasters on the active sheet follow the sheet's view.
    fn sheet_may_hold_rasters(&self) -> bool {
        self.session.current_layout != "Model" && (self.has_underlays() || self.has_region_images())
    }

    /// World units per physical pixel of the current layout's view: the model
    /// camera's in Model, the sheet camera's in a paper layout. `None` until
    /// a render captured real bounds.
    fn layout_world_per_pixel(&self) -> Option<f32> {
        let v = self.view_state.last_world_per_pixel.get();
        (v > 0.0 && v.is_finite()).then(|| v / self.display_scale_factor())
    }

    /// World XY rectangle of the model view when it looks straight down
    /// (orthographic plan view); `None` otherwise.
    fn plan_view_rect(&self) -> Option<[f64; 4]> {
        if self.session.current_layout != "Model" {
            return None;
        }
        self.layout_plan_view_rect()
    }

    /// World XY rectangle of the current layout's view when it looks straight
    /// down (orthographic plan view) — model space in Model, the sheet in a
    /// paper layout; `None` otherwise.
    fn layout_plan_view_rect(&self) -> Option<[f64; 4]> {
        Self::plan_rect_of(&self.view_state.camera.borrow(), self.view_aspect())
    }

    /// World XY rectangle a camera shows in a view `aspect` wide for its
    /// height, when it looks straight down (orthographic plan view); `None`
    /// otherwise.
    pub fn plan_rect_of(cam: &view::camera::Camera, aspect: f64) -> Option<[f64; 4]> {
        if !matches!(cam.projection, view::camera::Projection::Orthographic) {
            return None;
        }
        if (cam.rotation * glam::Vec3::NEG_Z).z > -0.9999 {
            return None;
        }
        let h = f64::from(cam.ortho_size());
        let w = h * aspect;
        let right = (cam.rotation * glam::Vec3::X).as_dvec3();
        let up = (cam.rotation * glam::Vec3::Y).as_dvec3();
        let (hx, hy) = (
            (right.x * w).abs() + (up.x * h).abs(),
            (right.y * w).abs() + (up.y * h).abs(),
        );
        let t = cam.target;
        let rect = [t.x - hx, t.y - hy, t.x + hx, t.y + hy];
        rect.iter().all(|v| v.is_finite()).then_some(rect)
    }

    /// Width over height of the view last drawn (1 before the first frame).
    pub fn view_aspect(&self) -> f64 {
        let aspect = f64::from(self.view_state.last_view_aspect.get());
        if aspect.is_finite() && aspect > 0.0 {
            aspect
        } else {
            1.0
        }
    }

    /// The root drawing's geographic location (GEODATA), when it has one.
    /// Xref and paper-space GEODATA never become the scene CRS by handle order.
    pub fn geo_data(&self) -> Option<&document::objects::GeoData> {
        crate::catalog::crs::model_space_geo_data(&self.session.document)
    }

    pub fn refresh_object_data_cache(&mut self) {
        self.caches.object_data_cache = crate::entities::object_data::build_cache(&self.session.document);
    }

    /// World units per screen pixel at the current viewport size. Returns
    /// `None` until the first render captures real bounds.
    ///
    /// Also returns `None` in paper space: `last_world_per_pixel` tracks the
    /// model camera, so a cached value applied to mm-sheet entity AABBs would
    /// be a stale model-world wpp and cull every paper-space annotation.
    /// Paper-space callers use their own scale instead.
    pub fn world_per_pixel(&self) -> Option<f32> {
        if self.session.current_layout != "Model" {
            return None;
        }
        let v = self.view_state.last_world_per_pixel.get();
        if v > 0.0 && v.is_finite() {
            Some(v)
        } else {
            None
        }
    }

    /// Called from the render path with the current widget bounds so the
    /// LOD pixel-size culler knows how big one world unit projects to.
    pub fn set_render_pixel_scale(&self, width_px: f32, height_px: f32) {
        if !width_px.is_finite() || !height_px.is_finite() || height_px <= 0.0 {
            return;
        }
        let cam = self.view_state.camera.borrow();
        // Orthographic only. (Perspective varies with depth — we'd want a
        // depth-aware scale per entity. Skipped for now.)
        self.view_state.last_view_aspect.set(width_px / height_px);
        let h = cam.ortho_size();
        let world_per_px = (2.0 * h) / height_px;
        if world_per_px.is_finite() && world_per_px > 0.0 {
            self.view_state.last_world_per_pixel.set(world_per_px);
        }
    }

    /// Get (or build on miss) the block-definition cache for the current epoch.
    /// Built single-threaded — recursive nested expansion makes parallelization
    /// fiddly and the cache only rebuilds when geometry actually changes.
    /// Whether any block definition holds an annotative member, the only way
    /// the annotation scale reaches a definition's wires.
    fn blocks_hold_annotative(&self) -> bool {
        !self.annotative_blocks().is_empty()
    }

    /// The block definitions holding an annotative member (or a reference to
    /// an annotative block), by block epoch: what a new annotation scale
    /// rebuilds of a block cache.
    fn annotative_blocks(&self) -> Arc<HashSet<String>> {
        if let Some((epoch, names)) = self.memos.blocks_hold_annotative.borrow().as_ref() {
            if *epoch == self.epochs.block_epoch {
                return Arc::clone(names);
            }
        }
        let document = &self.session.document;
        let names: HashSet<String> = document
            .block_records
            .iter()
            .filter(|record| {
                let name = record.name.to_ascii_lowercase();
                !record.is_layout()
                    && !name.starts_with("*model_space")
                    && !name.starts_with("*paper_space")
                    && record.entity_handles.iter().any(|&handle| {
                        document.get_entity(handle).is_some_and(|entity| {
                            crate::scene::annotative::is_annotative(document, entity)
                                || matches!(entity, EntityType::Insert(insert)
                                    if crate::scene::annotative::block_is_annotative(document, &insert.block_name))
                        })
                    })
            })
            .map(|record| record.name.clone())
            .collect();
        let names = Arc::new(names);
        *self.memos.blocks_hold_annotative.borrow_mut() = Some((self.epochs.block_epoch, Arc::clone(&names)));
        names
    }

    /// Blocks whose drawing follows the annotation scale: annotative ones,
    /// those holding an annotative member, and any block referencing one of
    /// those at any depth.
    pub(crate) fn scale_reaching_blocks(&self) -> Arc<HashSet<String>> {
        if let Some((epoch, names)) = self.memos.scale_reaching_blocks.borrow().as_ref() {
            if *epoch == self.epochs.block_epoch {
                return Arc::clone(names);
            }
        }
        let document = &self.session.document;
        let mut reached: HashSet<String> = self.annotative_blocks().iter().map(|name| name.to_ascii_uppercase()).collect();
        // One pass for each block's referencing blocks, then a walk up from
        // the annotative ones: re-scanning every definition until nothing
        // grew cost tens of milliseconds on a large drawing.
        let mut parents: HashMap<String, Vec<String>> = HashMap::default();
        for record in document.block_records.iter() {
            let name = record.name.to_ascii_uppercase();
            if crate::scene::annotative::block_is_annotative(document, &record.name) {
                reached.insert(name.clone());
            }
            for &handle in &record.entity_handles {
                if let Some(EntityType::Insert(insert)) = document.get_entity(handle) {
                    parents.entry(insert.block_name.to_ascii_uppercase()).or_default().push(name.clone());
                }
            }
        }
        let mut queue: Vec<String> = reached.iter().cloned().collect();
        while let Some(name) = queue.pop() {
            for parent in parents.get(&name).into_iter().flatten() {
                if reached.insert(parent.clone()) {
                    queue.push(parent.clone());
                }
            }
        }
        let reached = Arc::new(reached);
        *self.memos.scale_reaching_blocks.borrow_mut() = Some((self.epochs.block_epoch, Arc::clone(&reached)));
        reached
    }

    /// Whether the annotation scale reaches a viewport's fills, images or
    /// meshes: an annotative hatch, an annotative block (scaled whole at its
    /// reference) or an annotative block member. Without one, viewports of
    /// every scale share them (a new MVIEW scale rebuilt every fill, ~90 ms).
    fn fills_follow_scale(&self) -> bool {
        if let Some((epoch, follows)) = self.memos.fills_follow_scale.get() {
            if epoch == self.epochs.geometry_epoch {
                return follows;
            }
        }
        let document = &self.session.document;
        let follows = self.blocks_hold_annotative()
            || document
                .block_records
                .iter()
                .any(|record| crate::scene::annotative::block_is_annotative(document, &record.name))
            || self.models.hatches.keys().any(|&handle| {
                document
                    .get_entity(handle)
                    .is_some_and(|entity| crate::scene::annotative::is_annotative(document, entity))
            });
        self.memos.fills_follow_scale.set(Some((self.epochs.geometry_epoch, follows)));
        follows
    }

    /// Whether the annotation scale reaches an image or a solid: only through
    /// a block it reaches (an annotative one, or one holding annotative
    /// members) that holds one. Images and solids are never annotative
    /// themselves, so otherwise every viewport scale shares them.
    fn solids_follow_scale(&self) -> bool {
        if let Some((epoch, follows)) = self.memos.solids_follow_scale.get() {
            if epoch == self.epochs.block_epoch {
                return follows;
            }
        }
        let reached = self.scale_reaching_blocks();
        let follows = !reached.is_empty() && {
            let document = &self.session.document;
            // Blocks holding a solid or an image, at any depth.
            let mut parents: HashMap<String, Vec<String>> = HashMap::default();
            let mut holding: HashSet<String> = HashSet::default();
            for record in document.block_records.iter() {
                let name = record.name.to_ascii_uppercase();
                for &handle in &record.entity_handles {
                    match document.get_entity(handle) {
                        Some(EntityType::Insert(insert)) => {
                            parents.entry(insert.block_name.to_ascii_uppercase()).or_default().push(name.clone());
                        }
                        Some(
                            EntityType::Solid3D(_)
                            | EntityType::Region(_)
                            | EntityType::Body(_)
                            | EntityType::Surface(_)
                            | EntityType::Mesh(_)
                            | EntityType::PolyfaceMesh(_)
                            | EntityType::PolygonMesh(_)
                            | EntityType::RasterImage(_)
                            | EntityType::Ole2Frame(_),
                        ) => {
                            holding.insert(name.clone());
                        }
                        _ => {}
                    }
                }
            }
            let mut queue: Vec<String> = holding.iter().cloned().collect();
            while let Some(name) = queue.pop() {
                for parent in parents.get(&name).into_iter().flatten() {
                    if holding.insert(parent.clone()) {
                        queue.push(parent.clone());
                    }
                }
            }
            reached.iter().any(|name| holding.contains(name))
        };
        self.memos.solids_follow_scale.set(Some((self.epochs.block_epoch, follows)));
        follows
    }

    /// Whether the block caches hold every definition `entity` is drawn with.
    /// They hold only blocks in use when they were built; the first use of
    /// another draws it without the draw order of its members, until the next
    /// rebuild.
    pub fn block_caches_hold(&self, entity: &EntityType) -> bool {
        !entity_uses_block_cache(entity)
            || self
                .caches
                .block_defn_cache
                .borrow()
                .values()
                .all(|(_, cache)| cache.holds_blocks_of(&self.session.document, entity))
    }

    pub fn block_cache_arc_for(
        &self,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        viewport: Option<Handle>,
    ) -> Arc<cache::block_cache::BlockCache> {
        // A viewport only changes block content through its layer overrides.
        // One without any draws the blocks like every other, so it shares
        // their cache instead of rebuilding every definition for itself.
        let viewport = viewport.filter(|_| self.viewport_style_key(viewport) != 0);
        // The scale reaches a definition only through annotative members: with
        // none, every viewport scale shares one cache instead of rebuilding
        // all definitions per scale (~120 ms each new MVIEW scale).
        let annotation_scale_handle = annotation_scale_handle.filter(|_| self.blocks_hold_annotative());
        // Showing every annotative object or not (on in Model, off on a sheet
        // by default) reaches a definition the same way: with none, Model and
        // the sheets share one cache instead of rebuilding every definition
        // on the first switch between them.
        let all_visible = all_visible || !self.blocks_hold_annotative();
        let bg = self.current_bg();
        // Everything but the scale: caches of one family differ only in their
        // annotative members.
        let mut key = 0u64;
        for component in self.key_bg(bg) {
            key = key.rotate_left(13) ^ component.to_bits() as u64;
        }
        key = key.rotate_left(13) ^ all_visible as u64;
        key = key.rotate_left(13) ^ viewport.map(|handle| handle.value()).unwrap_or(0);
        // Loading a linetype does not move the block epoch, and a cache built
        // before the drawing had a complex one kept no path for its children.
        key = key.rotate_left(13) ^ crate::catalog::linetypes::defines_complex_lt(&self.session.document) as u64;
        // Members bake their block-local rank from the depth map, so a full
        // rebuild that moves depths without a block edit (a pasted block's
        // members after BCLOSE, #5167) must not hand back the old ranks.
        self.draw_depth_map();
        key = key.rotate_left(13) ^ self.draw_depth_generation();
        key ^= u64::from(self.tessellation.off_plan.get()) << 63;
        let text_halos = self.session.visibility.text_halos.layers();
        if !text_halos.is_empty() {
            key = key.rotate_left(13) ^ std::hash::BuildHasher::hash_one(&rustc_hash::FxBuildHasher, text_halos);
        }
        let family = key;
        let scale_mix = |handle: Option<Handle>| {
            handle.map_or(0, |handle| (handle.value() | 1 << 56).wrapping_mul(0x9E37_79B9_7F4A_7C15))
        };
        let key = family ^ scale_mix(annotation_scale_handle);
        let stale = {
            let cache = self.caches.block_defn_cache.borrow();
            match cache.get(&key) {
                Some((epoch, arc)) if *epoch == self.epochs.block_epoch => return Arc::clone(arc),
                Some((epoch, arc)) => Some((*epoch, Arc::clone(arc))),
                None => None,
            }
        };
        // Only layers were switched since this cache was built: rebuild the
        // definitions that hold their objects, keep the rest.
        if let (Some((epoch, old)), Some((from, to, names))) =
            (stale, self.memos.block_visibility_edits.as_ref())
        {
            if epoch == *from && *to == self.epochs.block_epoch {
                let started = crate::perf::enabled().then(iced::time::Instant::now);
                let solid_snaps = self.block_solid_snaps();
                let snaps_ms = crate::perf::elapsed_ms(started);
                let t_depths = started.map(|_| iced::time::Instant::now());
                let depths = self.draw_depth_map();
                let depths_ms = crate::perf::elapsed_ms(t_depths);
                let mut built = old.with_rebuilt_blocks(
                    &self.session.document,
                    names,
                    1.0,
                    annotation_scale_handle,
                    all_visible,
                    bg,
                    viewport,
                    &depths,
                    &solid_snaps,
                    self.display_options(),
                );
                if self.constraint_shading_active() {
                    built.disable_prototypes();
                }
                built.scale_handle = annotation_scale_handle;
                built.refedit_placements = self.caches.refedit_placements.clone();
                if started.is_some() {
                    crate::perf_record!(
                        "[perf] blk_cache-rebuild total={:.1}ms solid_snaps={snaps_ms:.1}ms depths={depths_ms:.1}ms changed={}",
                        crate::perf::elapsed_ms(started),
                        names.len(),
                    );
                }
                let arc = Arc::new(built);
                if viewport.is_none()
                    && names.len() >= 64
                    && self.caches.model_layer_restore.borrow().is_some()
                {
                    self.remember_visible_blocks(key, epoch, old, &arc);
                }
                let mut cache = self.caches.block_defn_cache.borrow_mut();
                self.bound_block_defn_cache(&mut cache);
                cache.insert(key, (self.epochs.block_epoch, Arc::clone(&arc)));
                return arc;
            }
        }
        // Another scale of the same family is current: only the definitions
        // holding annotative members differ (85 ms for every definition of a
        // large drawing on each new viewport scale).
        let sibling = (!self.constraint_shading_active())
            .then(|| {
                let cache = self.caches.block_defn_cache.borrow();
                cache
                    .iter()
                    .find(|(other, (epoch, defns))| {
                        *epoch == self.epochs.block_epoch
                            && **other ^ scale_mix(defns.scale_handle) == family
                    })
                    .map(|(_, (_, defns))| Arc::clone(defns))
            })
            .flatten();
        if let Some(sibling) = sibling {
            let started = crate::perf::enabled().then(iced::time::Instant::now);
            let names = self.annotative_blocks();
            let mut built = sibling.with_rebuilt_blocks(
                &self.session.document,
                &names,
                1.0,
                annotation_scale_handle,
                all_visible,
                bg,
                viewport,
                &self.draw_depth_map(),
                &self.block_solid_snaps(),
                self.display_options(),
            );
            built.scale_handle = annotation_scale_handle;
            built.refedit_placements = self.caches.refedit_placements.clone();
            if started.is_some() {
                crate::perf_record!(
                    "[perf] blk_cache-scale total={:.1}ms rebuilt={}",
                    crate::perf::elapsed_ms(started),
                    names.len()
                );
            }
            let arc = Arc::new(built);
            let mut cache = self.caches.block_defn_cache.borrow_mut();
            self.bound_block_defn_cache(&mut cache);
            cache.insert(key, (self.epochs.block_epoch, Arc::clone(&arc)));
            return arc;
        }
        // Block definitions are cached at block-local size (annotation scale
        // 1.0). An annotative block scales as ONE unit at the INSERT level, so
        // its internal geometry / text / attributes must NOT be scaled
        // individually because that would apply the same scale twice.
        let solid_snaps = self.block_solid_snaps();
        let mut built = cache::block_cache::BlockCache::build_with_solid_snaps(
            &self.session.document,
            1.0,
            annotation_scale_handle,
            all_visible,
            bg,
            viewport,
            &self.draw_depth_map(),
            &solid_snaps,
            self.display_options(),
        );
        if self.constraint_shading_active() {
            built.disable_prototypes();
        }
        built.scale_handle = annotation_scale_handle;
        built.refedit_placements = self.caches.refedit_placements.clone();
        built.text_halos = Arc::clone(text_halos);
        let arc = Arc::new(built);
        let mut cache = self.caches.block_defn_cache.borrow_mut();
        cache.retain(|_, (epoch, _)| *epoch == self.epochs.block_epoch);
        self.bound_block_defn_cache(&mut cache);
        cache.insert(key, (self.epochs.block_epoch, Arc::clone(&arc)));
        arc
    }

    /// Snap points of the solids inside block definitions. Parsing their
    /// bodies for face centres took over half a second on a drawing with many
    /// block solids, and every viewport's block cache asked again (#2861), so
    /// the map is kept until the geometry changes.
    fn block_solid_snaps(&self) -> Arc<BlockSolidSnaps> {
        {
            let mut cache = self.caches.block_solid_snaps_cache.borrow_mut();
            if let Some((epoch, snaps)) = cache.as_mut() {
                if *epoch == self.epochs.geometry_epoch || self.visibility_changes_only_since(*epoch) {
                    // Points are derived from the solid's shape, regardless
                    // of whether the layer is currently shown.
                    *epoch = self.epochs.geometry_epoch;
                    return Arc::clone(snaps);
                }
            }
        }
        let snaps: Arc<BlockSolidSnaps> = Arc::new(
            self.models.block_meshes
                .keys()
                .map(|handle| (*handle, self.solid_snap_points(*handle)))
                .filter(|(_, points)| !points.is_empty())
                .collect(),
        );
        *self.caches.block_solid_snaps_cache.borrow_mut() =
            Some((self.epochs.geometry_epoch, Arc::clone(&snaps)));
        snaps
    }

    /// Each entry holds every block definition built for one viewport, and
    /// layout switches leave the block epoch alone: one entry per viewport
    /// ever shown piled up until memory ran out (#3260). Keep what one frame
    /// draws (model tiles count as 4) plus a little slack.
    fn bound_block_defn_cache(
        &self,
        cache: &mut HashMap<u64, (u64, Arc<cache::block_cache::BlockCache>)>,
    ) {
        if cache.len() > self.frame_wire_set_count().max(4) + 2 {
            cache.clear();
        }
    }

    /// Install loader-thread geometry into this scene's Model resident cache.
    ///
    /// The target scene has a different epoch from the temporary loader scene,
    /// so only immutable geometry is transferred and re-stamped here. The
    /// optional interaction index is cached against the exact same `Arc`.
    /// Adopt what the loader built from the drawing as it was at
    /// `epoch` / `block_epoch` (when the open finished). Edits made since
    /// are patched in from the journal like any stale set; past what the
    /// journal holds, or under another sheet colour, nothing is kept. What
    /// this scene already built for itself meanwhile is left alone.
    pub fn install_prepared_sheet(&self, mut prepared: PreparedSheet, epoch: u64, block_epoch: u64) {
        if prepared.paper_bg != self.view_state.paper_bg_color
            || !self.parametrics.hidden_dynamic_dimensions.is_empty()
            || epoch < self.tessellation.geometry_journal_floor.get()
            || (epoch != self.epochs.geometry_epoch && self.replay_since(epoch).is_none())
        {
            if crate::perf::enabled() {
                crate::perf_record!("[perf] sheet-prewarm dropped epoch={epoch} now={}", self.epochs.geometry_epoch);
            }
            return;
        }
        if crate::perf::enabled() {
            crate::perf_record!(
                "[perf] sheet-prewarm installed sets={} epoch={epoch} now={}",
                prepared.sets.len(),
                self.epochs.geometry_epoch
            );
        }
        let mut prewarm = Vec::new();
        {
            let model = self.model_space_block_handle();
            // The GPU copy of a viewport's model can be built ahead only for
            // exactly the wires it will draw: model content nothing filters,
            // in a drawing whose 3D faces are not split off them, unchanged
            // since the copy it was drawn from.
            let ahead = epoch == self.epochs.geometry_epoch;
            let mut sets = self.tessellation.resident_wire_sets.borrow_mut();
            for (key, mut set) in prepared.sets {
                if let std::collections::hash_map::Entry::Vacant(slot) = sets.entry(key) {
                    set.epoch = epoch;
                    set.gen = WIRE_CONTENT_GEN.fetch_add(1, Ordering::Relaxed);
                    // Unused so far: what memory pressure lets go first, before
                    // anything this scene drew.
                    set.used = std::cell::Cell::new(0);
                    if ahead && set.block == model && set.unfiltered && prepared.primary.contains(&key) {
                        prewarm.push((set.gen, Arc::clone(&set.wires)));
                    }
                    slot.insert(set);
                }
            }
            if let Some(reached) = prepared.scale_reaching_blocks.take() {
                let mut memo = self.memos.scale_reaching_blocks.borrow_mut();
                if memo.is_none() && block_epoch == self.epochs.block_epoch {
                    *memo = Some((block_epoch, reached));
                }
            }
            // A new viewport scale derives its fills from these walks.
            {
                let mut walks = self.memos.instanced_fills.borrow_mut();
                for (inputs, mut walk) in std::mem::take(&mut prepared.instanced_fills) {
                    walk.epoch = epoch;
                    walks.entry(inputs).or_insert(walk);
                }
            }
            // The worker's memo reads its runs from one of these sets: park it
            // for the first paper-background build (a new viewport scale).
            if let Some(mut memo) = prepared.memo {
                memo.epoch = epoch;
                memo.drops = self.tessellation.resident_memo_drops.get();
                memo.backing_gen = backing_gen(&*sets, &memo.backing);
                *self.tessellation.parked_resident_memo.borrow_mut() = Some(memo);
            }
            // Within the memory budget as any other set; these go first.
            let shown = if self.session.current_layout == "Model" {
                0
            } else {
                self.paper_viewport_handles().2.len()
            };
            let before: Vec<u64> = sets.keys().copied().collect();
            self.prune_resident_wire_sets(&mut sets, shown);
            if crate::perf::enabled() {
                crate::perf_record!(
                    "[perf] sheet-prewarm kept={:x?} dropped={:x?}",
                    sets.keys().collect::<Vec<_>>(),
                    before.iter().filter(|key| !sets.contains_key(key)).collect::<Vec<_>>()
                );
            }
        }
        if !prewarm.is_empty() {
            let depths = self.draw_depth_map();
            let depth_generation = self.draw_depth_side_generation(false);
            for (gen, wires) in prewarm {
                pipeline::request_arena_prewarm(pipeline::ArenaPrewarmRequest {
                    // The `wire_content_id` of a viewport showing it: the
                    // set's own id. A slot takes a pooled arena by id alone,
                    // so one filed under any other id was taken by whatever
                    // content came to have it, another sheet's model at
                    // another viewport scale.
                    content_id: gen,
                    depth_generation,
                    wires,
                    depths: Arc::clone(&depths),
                    face3d: Arc::clone(&prepared.face3d),
                });
            }
        }
        let mut fills = self.caches.frozen_hatch_cache.borrow_mut();
        for (key, arc) in prepared.fills {
            fills.entry(key).or_insert((epoch, 0, arc));
        }
        drop(fills);
        let mut wipeouts = self.caches.frozen_wipeout_cache.borrow_mut();
        for (key, arc) in prepared.wipeouts {
            wipeouts.entry(key).or_insert((epoch, arc));
        }
        drop(wipeouts);
        // Kept only while nothing changed at all: this cache has no journal
        // replay, it is current or rebuilt.
        if epoch == self.epochs.geometry_epoch {
            let mut meshes = self.caches.frozen_mesh_cache.borrow_mut();
            for (key, arc) in prepared.meshes {
                meshes.entry(key).or_insert((epoch, arc));
            }
        }
        let mut defns = self.caches.block_defn_cache.borrow_mut();
        for (key, cache) in prepared.block_defns {
            defns.entry(key).or_insert((block_epoch, cache));
        }
        drop(defns);
        // What this scene built for a space itself stays: these only fill
        // free places, as the oldest.
        offer_by_space(&mut self.caches.insert_hatch_cache.borrow_mut(), epoch, prepared.fill_hatches);
        offer_by_space(
            &mut self.caches.interaction_handle_index_cache.borrow_mut(),
            epoch,
            prepared.fill_indexes,
        );
    }

    fn install_prepared_block_defns(&self, block_defns: Vec<(u64, Arc<cache::block_cache::BlockCache>)>) {
        if block_defns.is_empty() {
            return;
        }
        let epoch = self.epochs.block_epoch;
        let mut cache = self.caches.block_defn_cache.borrow_mut();
        for (key, defns) in block_defns {
            cache.insert(key, (epoch, defns));
        }
    }

    pub fn install_prepared_open_geometry(&self, prepared: PreparedOpenGeometry) {
        *self.caches.dependency_index_cache.borrow_mut() = prepared.dependency_index;
        if let Some(index) = prepared.entity_index {
            *self.caches.entity_index_cache.borrow_mut() = Some((self.epochs.geometry_epoch, index));
        }
        // The loader tessellated before the constraints were read, so its
        // wires still hold the dynamic dimensions that must stay hidden.
        if !self.parametrics.hidden_dynamic_dimensions.is_empty() {
            return;
        }
        // Nor had it the resolved review notes, which draw faded or hidden.
        if !self.session.visibility.resolved_notes.is_empty() {
            return;
        }
        if prepared.wires.is_empty() && prepared.resident_layout.is_none() {
            // Nothing for Model; the sheet's block definitions, memo and
            // draw order still describe the drawing as it is.
            self.install_prepared_block_defns(prepared.block_defns);
            if let Some(mut depths) = prepared.draw_depths {
                depths.epoch = self.epochs.geometry_epoch;
                *self.caches.draw_depth_cache.borrow_mut() = Some(depths);
            }
            if !prepared.tess_memo.is_empty() {
                self.note_resident_memo_drop();
                *self.tessellation.resident_tess_memo.borrow_mut() = prepared.tess_memo;
                *self.tessellation.resident_memo_backing.borrow_mut() = prepared.tess_memo_backing;
                self.tessellation.resident_tess_guard.set(prepared.tess_guard);
                self.tessellation.resident_tess_guard_parts.set(prepared.tess_guard_parts);
                self.tessellation.resident_tess_atlas.set(prepared.tess_atlas);
                self.tessellation.resident_tess_complex_lt.set(prepared.tess_complex_lt);
            }
            return;
        }
        let block = self.model_space_block_handle();
        let scale = crate::scene::annotative::scale_handle_by_name(
            &self.session.document,
            &self.session.document.header.current_annotation_scale,
        );
        // The loader built the Model view's set, against the model background.
        let spec = self.view_spec(block, None, scale, None, None).with_bg(self.view_state.bg_color);
        let key = self.resident_wire_key(&spec);
        let gen = WIRE_CONTENT_GEN.fetch_add(1, Ordering::Relaxed);
        self.tessellation.last_model_wire_gen.set(gen);
        self.tessellation.resident_wire_sets.borrow_mut().insert(
            key,
            ResidentWireSet {
                estimated_bytes: Self::resident_wire_bytes(&prepared.wires.wires),
                epoch: self.epochs.geometry_epoch,
                gen,
                used: std::cell::Cell::new(resident_touch()),
                wires: Arc::clone(&prepared.wires.wires),
                points: prepared.wires.points,
                layout: prepared.resident_layout,
                block,
                unfiltered: true,
                family: self.resident_wire_family(&spec),
                annotation: self.annotation_context(&spec),
            },
        );
        // Adopt the loader thread's tessellation memo so the first edit patches
        // the entities it touched instead of rebuilding every one of them.
        if !prepared.tess_memo.is_empty() {
            self.note_resident_memo_drop();
            *self.tessellation.resident_tess_memo.borrow_mut() = prepared.tess_memo;
            *self.tessellation.resident_memo_backing.borrow_mut() = prepared.tess_memo_backing;
            self.tessellation.resident_tess_guard.set(prepared.tess_guard);
            self.tessellation.resident_tess_guard_parts.set(prepared.tess_guard_parts);
            self.tessellation.resident_tess_atlas.set(prepared.tess_atlas);
            // Model space, outside any viewport, when it was built last.
            self.tessellation.resident_tess_complex_lt.set(prepared.tess_complex_lt);
        }
        // Reuse the loader's draw-order map with this scene's epoch.
        if let Some(mut depths) = prepared.draw_depths {
            depths.epoch = self.epochs.geometry_epoch;
            *self.caches.draw_depth_cache.borrow_mut() = Some(depths);
        }
        // Same for the block definitions, stamped with this scene's block
        // epoch: the document has not been touched between the loader
        // finishing and this call, so they describe it exactly.
        self.install_prepared_block_defns(prepared.block_defns);
        if let Some(index) = prepared.interaction_index {
            self.cache_interaction_index(self.epochs.geometry_epoch, prepared.wires.wires, index);
        }
        if let Some((space_key, index)) = prepared.handle_index {
            keep_by_space(
                &mut self.caches.interaction_handle_index_cache.borrow_mut(),
                (self.epochs.geometry_epoch, space_key, index),
            );
        }
        if let Some((space_key, hatches)) = prepared.insert_hatches {
            keep_by_space(
                &mut self.caches.insert_hatch_cache.borrow_mut(),
                (self.epochs.geometry_epoch, space_key, hatches),
            );
        }
    }

}

mod invalidation;

impl Scene {

    /// Prepare display geometry without changing the entity or resident caches.
    pub fn prepare_solid_model_display(
        &self,
        handle: Handle,
        solid: &ocs_solid::model::Brep,
    ) -> Option<(MeshLodSet, Vec<document::entities::Wire>, [f64; 3])> {
        let color = self
            .session.document
            .get_entity(handle)
            .map(|e| self.render_style(e).0)
            .unwrap_or([0.8, 0.8, 0.85, 1.0]);
        let facet_resolution = self.session.document.header.facet_resolution;
        let chordal_deflection =
            crate::entities::solid3d::display_deflection(&self.session.document.header, facet_resolution);
        let (isolines, planar_isolines) = match self.session.document.get_entity(handle) {
            Some(EntityType::Surface(surface)) => (
                crate::entities::solid3d::surface_isoline_counts(surface),
                Some(crate::entities::solid3d::surface_property_state(surface).isolines),
            ),
            _ => (
                [crate::entities::solid3d::clamp_header_isolines(self.session.document.header.isolines); 2],
                None,
            ),
        };
        let (mut set, wires, center) = crate::scene::model::solid_model::display_from_solid(
            solid,
            color,
            facet_resolution,
            chordal_deflection,
            isolines,
            planar_isolines,
        )?;
        let name = handle.value().to_string();
        for mesh in &mut set.lods {
            mesh.name = name.clone();
        }
        if let Some(entity) = self.session.document.get_entity(handle) {
            crate::scene::model::material_model::resolve_material_with_base(
                &self.session.document,
                entity,
                color,
                None,
                self.models.material_base_dir.as_deref(),
            )
            .apply_to_with_face_overrides(
                &mut set,
                &self.session.document,
                self.models.material_base_dir.as_deref(),
            );
            crate::scene::model::visual_style_model::apply_mesh_visual_style(
                &mut set,
                &self.session.document,
                entity,
            );
        }
        Some((set, wires, center))
    }

    /// Commit a prepared display without tessellating the body a second time.
    pub fn register_prepared_solid_model(
        &mut self,
        handle: Handle,
        solid: ocs_solid::model::Brep,
        display: (MeshLodSet, Vec<document::entities::Wire>, [f64; 3]),
    ) -> bool {
        let (mut set, wires, center) = display;
        // New command results can be prepared before their handle exists.
        // Apply the committed entity's actual style without retessellating.
        if let Some(entity) = self.session.document.get_entity(handle) {
            let color = self.render_style(entity).0;
            for mesh in &mut set.lods {
                mesh.name = handle.value().to_string();
                mesh.color = color;
            }
            crate::scene::model::material_model::resolve_material_with_base(
                &self.session.document,
                entity,
                color,
                None,
                self.models.material_base_dir.as_deref(),
            )
            .apply_to_with_face_overrides(
                &mut set,
                &self.session.document,
                self.models.material_base_dir.as_deref(),
            );
            crate::scene::model::visual_style_model::apply_mesh_visual_style(
                &mut set,
                &self.session.document,
                entity,
            );
        }
        if let Some(entity) = self.session.document.get_entity_mut(handle) {
            let reference = document::types::Vector3::new(center[0], center[1], center[2]);
            match entity {
                EntityType::Solid3D(entity) => {
                    entity.point_of_reference = reference;
                    entity.wires = wires;
                    entity.silhouettes.clear();
                }
                EntityType::Surface(entity) => {
                    entity.point_of_reference = reference;
                    entity.wires = wires;
                    entity.silhouettes.clear();
                }
                _ => {}
            }
        }
        self.models.meshes.insert(handle, set);
        self.models.solid_models.insert(handle, solid);
        self.sync_solid_reference_point(handle);
        self.bump_entities(&[(handle, ChangeKind::Modified)]);
        true
    }

    /// Cache and display a Model-tab kernel solid. A failed preparation leaves
    /// the previous entity, body and mesh untouched.
    pub fn register_solid_model(&mut self, handle: Handle, solid: ocs_solid::model::Brep) -> bool {
        let Some(display) = self.prepare_solid_model_display(handle, &solid) else {
            return false;
        };
        if !display.0.complete
            && matches!(
                self.session.document.solid_history_operation(handle),
                Some(document::objects::SolidHistoryOperation::Loft(_))
            )
        {
            return false;
        }
        self.register_prepared_solid_model(handle, solid, display)
    }

    /// `BACKGROUND` change picks up the new `adapt_to_bg` result without
    /// re-tessellating ACIS geometry. Caller must bump `geometry_epoch`
    /// afterwards so the GPU re-uploads the now-updated colour data.
    pub fn recolor_meshes(&mut self) {
        // Cache colour lookups by handle to avoid borrowing the document
        // re-entrantly through `render_style` inside a `&mut self` loop.
        // Covers both top-level solid meshes and block-definition meshes
        // (instanced per INSERT), so a solid recolours wherever it lives.
        // During REFEDIT, solids outside the edited set render faded.
        let bg = self.view_state.bg_color;
        let materials: HashMap<Handle, crate::scene::model::material_model::MeshMaterial> = self
            .models.meshes
            .keys()
            .chain(self.models.block_meshes.keys())
            .filter_map(|&h| {
                self.session.document.get_entity(h).map(|e| {
                    let color = self.render_style(e).0;
                    let mut material =
                        crate::scene::model::material_model::resolve_material_with_base(
                            &self.session.document,
                            e,
                            color,
                            None,
                            self.models.material_base_dir.as_deref(),
                        );
                    if let Some(keep) = &self.session.visibility.refedit_keep {
                        if !keep.contains(&h) {
                            material.diffuse = crate::scene::cache::block_cache::refedit_fade(
                                material.diffuse,
                                bg,
                                self.display_settings.display_options,
                            );
                        }
                    }
                    if self.models.meshes.contains_key(&h) {
                        material.diffuse = self.count_color(h, material.diffuse, bg);
                    }
                    (h, material)
                })
            })
            .collect();
        for (h, set) in self.models.meshes.iter_mut().chain(self.models.block_meshes.iter_mut()) {
            if let Some(material) = materials.get(h) {
                material.apply_to_with_face_overrides(
                    set,
                    &self.session.document,
                    self.models.material_base_dir.as_deref(),
                );
            }
            if let Some(entity) = self.session.document.get_entity(*h) {
                crate::scene::model::visual_style_model::apply_mesh_visual_style(
                    set,
                    &self.session.document,
                    entity,
                );
            }
            crate::scene::analysis::apply(set);
        }
    }

    /// Re-tessellates the shaded models and recolours them: the surface analysis turned on or
    /// off, or its options changed.
    pub fn invalidate_solid_meshes(&mut self) {
        self.populate_meshes_from_document();
        self.recolor_meshes();
        self.bump_geometry();
    }

    /// Shows the control net of the NURBS surface `handle` (CVSHOW): its rows and columns of
    /// control vertices drawn over the model until hidden.
    pub fn show_control_net(&mut self, handle: Handle, net: &solidcore_ops::surface_cvs::Net) {
        let mut wires = Vec::new();
        let at = |i: usize, j: usize| net.points[i * net.cols + j];
        let line = |points: Vec<[f64; 3]>, k: usize| {
            let mut wire = WireModel::solid_f64(
                format!("cv-net:{}:{k}", handle.value()),
                points,
                WireModel::hover(),
                false,
            );
            wire.set_fixed_screen_width(1.5);
            wire
        };
        for i in 0..net.rows {
            wires.push(line((0..net.cols).map(|j| at(i, j)).collect(), wires.len()));
        }
        for j in 0..net.cols {
            wires.push(line((0..net.rows).map(|i| at(i, j)).collect(), wires.len()));
        }
        self.highlights.cv_net_wires.insert(handle, wires);
    }

    /// Hides every control net shown (CVHIDE).
    pub fn hide_control_nets(&mut self) {
        self.highlights.cv_net_wires.clear();
    }

    /// Whether the control net of `handle` is shown.
    pub fn control_net_shown(&self, handle: Handle) -> bool {
        self.highlights.cv_net_wires.contains_key(&handle)
    }

    /// Recolour only the named cached solids after a property edit.
    pub fn recolor_meshes_for_handles(&mut self, handles: &[Handle]) {
        let bg = self.view_state.bg_color;
        let materials: HashMap<Handle, crate::scene::model::material_model::MeshMaterial> = handles
            .iter()
            .filter(|handle| {
                self.models.meshes.contains_key(handle) || self.models.block_meshes.contains_key(handle)
            })
            .filter_map(|&handle| {
                self.session.document.get_entity(handle).map(|entity| {
                    let color = self.render_style(entity).0;
                    let mut material =
                        crate::scene::model::material_model::resolve_material_with_base(
                            &self.session.document,
                            entity,
                            color,
                            None,
                            self.models.material_base_dir.as_deref(),
                        );
                    if self
                        .session.visibility.refedit_keep
                        .as_ref()
                        .is_some_and(|keep| !keep.contains(&handle))
                    {
                        material.diffuse =
                            crate::scene::cache::block_cache::refedit_fade(material.diffuse, bg, self.display_settings.display_options);
                    }
                    if self.models.meshes.contains_key(&handle) {
                        material.diffuse = self.count_color(handle, material.diffuse, bg);
                    }
                    (handle, material)
                })
            })
            .collect();
        for handle in handles {
            let Some(material) = materials.get(handle) else {
                continue;
            };
            if let Some(set) = self.models.meshes.get_mut(handle) {
                material.apply_to_with_face_overrides(
                    set,
                    &self.session.document,
                    self.models.material_base_dir.as_deref(),
                );
                if let Some(entity) = self.session.document.get_entity(*handle) {
                    crate::scene::model::visual_style_model::apply_mesh_visual_style(
                        set,
                        &self.session.document,
                        entity,
                    );
                }
                crate::scene::analysis::apply(set);
            } else if let Some(set) = self.models.block_meshes.get_mut(handle) {
                material.apply_to_with_face_overrides(
                    set,
                    &self.session.document,
                    self.models.material_base_dir.as_deref(),
                );
                if let Some(entity) = self.session.document.get_entity(*handle) {
                    crate::scene::model::visual_style_model::apply_mesh_visual_style(
                        set,
                        &self.session.document,
                        entity,
                    );
                }
            }
        }
    }

    /// Enter / leave the REFEDIT fade. `keep` holds the edited entities (left
    /// bright); everything else renders faded. Re-tessellates wires and
    /// recolours solids so the change shows immediately. (#136)
    pub fn set_refedit_keep(&mut self, keep: Option<HashSet<Handle>>) {
        self.caches.refedit_base.get_mut().take();
        self.session.visibility.refedit_keep = keep;
        self.recolor_meshes();
        // Fading is applied after the raw per-entity tessellation memo is read;
        // keep those expensive wires and only rebuild the resident assembly.
        self.bump_geometry_no_blocks();
    }

    /// The named blocks imported for REFEDIT were created directly in the
    /// document. Include their members in the draw-order update alongside the
    /// working copies, before the fade requests a full redraw.
    pub fn begin_refedit_display(&mut self, keep: HashSet<Handle>, blocks: Vec<String>) {
        if !blocks.is_empty() {
            let mut members = Vec::new();
            for name in &blocks {
                if let Some(record) = self.session.document.block_records.get(name) {
                    // A full depth map uses Document::entities(), which
                    // excludes the BLOCK and ENDBLK markers.
                    members.extend(record.entity_handles.iter().map(|&h| (h, ChangeKind::Added)));
                }
            }
            self.mark_block_definitions_dirty(blocks);
            self.bump_entities_restyled(&members);
        }
        self.set_refedit_fade_preserving_depth(Some(keep));
    }

    /// Discard removes working copies and temporary definitions through the
    /// normal erase journal. The edited reference itself was never replaced.
    pub fn discard_refedit_display(&mut self) {
        self.set_refedit_fade_preserving_depth(None);
    }

    fn set_refedit_fade_preserving_depth(&mut self, keep: Option<HashSet<Handle>>) {
        // A recolour doesn't reorder anything. Settle a warm depth map while
        // additions and removals are replayable so unchanged block definitions
        // retain their cached depths. Leave a cold map lazy.
        if self.caches.draw_depth_cache.get_mut().is_some() {
            self.update_draw_depth_map(keep.is_some());
        }
        self.set_refedit_keep(keep);
        if let Some(cache) = self.caches.draw_depth_cache.get_mut() {
            cache.epoch = self.epochs.geometry_epoch;
        }
    }

    /// Enter / leave the COUNT colouring; a no-op when nothing changed.
    /// Entering or leaving fades or restores the whole drawing; a change
    /// inside count mode recolours only the objects whose colour changed.
    pub fn set_count_display(&mut self, display: Option<CountDisplay>) {
        if self.highlights.count_display == display {
            return;
        }
        let old = std::mem::replace(&mut self.highlights.count_display, display);
        let (Some(old), Some(new)) = (old, self.highlights.count_display.as_ref()) else {
            self.caches.hatch_cache.borrow_mut().clear();
            self.recolor_meshes();
            self.bump_geometry_no_blocks();
            return;
        };
        let recoloured = (old.color, old.error_color) != (new.color, new.error_color);
        let class = |d: &CountDisplay, h: &Handle| (d.errors.contains(h), d.counted.contains(h));
        let changed: Vec<Handle> = old
            .counted
            .iter()
            .chain(&old.errors)
            .chain(&new.counted)
            .chain(&new.errors)
            .copied()
            .collect::<HashSet<Handle>>()
            .into_iter()
            .filter(|h| recoloured || class(&old, h) != class(new, h))
            .collect();
        self.recolor_meshes_for_handles(&changed);
        let changes: Vec<(Handle, ChangeKind)> = changed
            .into_iter()
            .map(|h| (h, ChangeKind::Modified))
            .collect();
        self.bump_entities_restyled(&changes);
    }

    /// The colour count mode gives an object drawn as part of `handle` (a
    /// top-level entity): the count colours, else faded; unchanged outside
    /// count mode.
    pub fn count_color(&self, handle: Handle, color: [f32; 4], bg: [f32; 4]) -> [f32; 4] {
        let color = if self.visibility_revealed(handle) {
            crate::scene::cache::block_cache::fade_toward_bg(color, bg)
        } else {
            color
        };
        let Some(count) = &self.highlights.count_display else {
            return color;
        };
        let [r, g, b, _] = if count.errors.contains(&handle) {
            count.error_color
        } else if count.counted.contains(&handle) {
            count.color
        } else {
            return crate::scene::cache::block_cache::fade_toward_bg(color, bg);
        };
        [r, g, b, color[3]]
    }

    /// Fade the colours of wires that belong to entities outside the REFEDIT
    /// keep set (no-op when not editing). The geometry is untouched, so
    /// hit-testing still works on faded entities. In count mode the counted
    /// references and the duplicates take the count colours instead.
    fn apply_refedit_fade(&self, wires: &mut Vec<WireModel>, bg: [f32; 4]) {
        // Block copies kept as stubs draw in their prototype's colour; while
        // copies are recoloured one by one they are expanded instead.
        if (self.highlights.count_display.is_some()
            || self.session.visibility.refedit_keep.is_some()
            || self.session.visibility.block_visibility_reveal)
            && wires.iter().any(|wire| wire.stub().is_some())
        {
            *wires = crate::scene::model::instance_model::expand_stubs(wires).into_owned();
        }
        // Only the copies that are resolved review notes are expanded to be
        // faded: the rest of the drawing keeps its instancing.
        let resolved = &self.session.visibility.resolved_notes;
        let resolved_stub = |wire: &WireModel| {
            wire.stub().is_some()
                && Self::handle_from_wire_name(&wire.name).is_some_and(|h| resolved.contains(&h))
        };
        if !resolved.is_empty() && wires.iter().any(resolved_stub) {
            let mut expanded = Vec::with_capacity(wires.len());
            for wire in wires.drain(..) {
                if resolved_stub(&wire) {
                    expanded.extend(
                        crate::scene::model::instance_model::expand_stubs(std::slice::from_ref(
                            &wire,
                        ))
                        .into_owned(),
                    );
                } else {
                    expanded.push(wire);
                }
            }
            *wires = expanded;
        }
        if let Some(count) = &self.highlights.count_display {
            for w in wires.iter_mut() {
                let (color, class) = match Self::handle_from_wire_name(&w.name) {
                    Some(h) if count.errors.contains(&h) => (count.error_color, 2u64),
                    Some(h) if count.counted.contains(&h) => (count.color, 1),
                    _ => (
                        crate::scene::cache::block_cache::fade_toward_bg(w.color, bg),
                        0,
                    ),
                };
                w.color = color;
                // Instances of one definition draw in one colour: counted and
                // duplicate references get instance groups of their own.
                // ponytail: tags the two top bits of the source id, which the
                // id counter never reaches.
                if let Some(instance) = w.render_instance.as_deref_mut() {
                    instance.source_id |= class << 62;
                }
            }
        }
        if self.session.visibility.block_visibility_reveal {
            for wire in wires.iter_mut() {
                if Self::handle_from_wire_name(&wire.name)
                    .is_some_and(|handle| self.visibility_revealed(handle))
                {
                    wire.color = crate::scene::cache::block_cache::fade_toward_bg(wire.color, bg);
                    if !wire.text_verts.is_empty() {
                        for vertex in &mut wire.text_verts {
                            vertex.color =
                                crate::scene::cache::block_cache::fade_toward_bg(vertex.color, bg);
                        }
                    }
                }
            }
        }
        // A resolved review note draws faded, like a revealed object.
        if !self.session.visibility.resolved_notes.is_empty() {
            for wire in wires.iter_mut() {
                if Self::handle_from_wire_name(&wire.name)
                    .is_some_and(|handle| self.session.visibility.resolved_notes.contains(&handle))
                {
                    wire.color = crate::scene::cache::block_cache::fade_toward_bg(wire.color, bg);
                    for vertex in &mut wire.text_verts {
                        vertex.color =
                            crate::scene::cache::block_cache::fade_toward_bg(vertex.color, bg);
                    }
                }
            }
        }
        if !self.session.visibility.revealed.is_empty() {
            for wire in wires.iter_mut() {
                if Self::handle_from_wire_name(&wire.name)
                    .is_some_and(|handle| self.reveal_only(handle))
                {
                    wire.color = crate::scene::cache::block_cache::fade_toward_bg(wire.color, bg);
                    if !wire.text_verts.is_empty() {
                        for vertex in &mut wire.text_verts {
                            vertex.color =
                                crate::scene::cache::block_cache::fade_toward_bg(vertex.color, bg);
                        }
                    }
                }
            }
        }
        let Some(keep) = &self.session.visibility.refedit_keep else {
            return;
        };
        for w in wires.iter_mut() {
            let handle = Self::handle_from_wire_name(&w.name);
            // A DWF underlay's page stays as it is outside the working set,
            // like an image or a PDF page; only its frame fades. A DGN
            // underlay's content fades with everything else.
            let dwf_page = w.is_display_only()
                && handle.is_some_and(|h| {
                    matches!(
                        self.session.document.get_entity(h),
                        Some(EntityType::Underlay(u))
                            if u.underlay_type == document::entities::UnderlayType::Dwf
                    )
                });
            let keep_bright = dwf_page || handle.is_some_and(|h| keep.contains(&h));
            if !keep_bright {
                w.color = crate::scene::cache::block_cache::refedit_fade(w.color, bg, self.display_settings.display_options);
            }
        }
    }

    /// Switch the active layout without pretending the document geometry
    /// changed. Resident wire sets already key on block/background, so keeping
    /// `geometry_epoch` stable lets Model and Paper retain their CPU/GPU data
    /// across tab switches. Only caches whose contents genuinely depend on the
    /// active layout or its background are dropped.
    pub fn set_current_layout(&mut self, name: String) {
        if self.session.current_layout != name {
            if self.tessellation.transient_prune_floor.get() == 0 {
                self.prune_idle_views();
            }
            self.session.persist_current_layout_state();
            // An entered viewport belongs to the sheet it sits on. Left set,
            // picks and snaps in the next space (the Block Editor opened from
            // a sheet viewport) still ran through that viewport (#5597).
            self.session.active_viewport = None;
            self.session.current_layout = name;
            self.load_current_layout_state();
            self.sync_active_space_to_document();
            self.recolor_meshes();
            *self.tessellation.wire_cache.borrow_mut() = None;
            *self.caches.interaction_mesh_cache.borrow_mut() = None;
            *self.caches.mesh_pick_lookup_cache.borrow_mut() = None;
            *self.caches.mesh_pick_boxes_cache.borrow_mut() = None;
            // Block references' fills stay: they are kept by interaction
            // space (`interaction_fill_space_key`), which already holds what
            // a layout changes for them, and only their outlines are read.
        }
    }

    pub fn load_current_layout_state(&mut self) {
        self.memos.display_plot_style_cache
            .borrow_mut()
            .retain(|(layout, _), _| layout != &self.session.current_layout);
        self.caches.styled_wire_cache.borrow_mut().clear();
        self.caches.styled_hatch_cache.borrow_mut().clear();
        self.caches.styled_wire_fill_cache.borrow_mut().clear();
        self.session.load_layout_header_fields();
    }

    /// Mirror the active space (Model tile-mode vs a paper layout) into the
    /// document's persisted settings so it round-trips on save: the `$TILEMODE`
    /// header (`show_model_space`) and the `CTAB` current-tab variable. The
    /// header also names the block of the sheet used last, which it keeps in
    /// the Model tab: a save gives that block the name `*Paper_Space`. The
    /// reader restores it via [`current_layout`] on open. Called whenever the
    /// active layout changes; the file otherwise always reopened in Model.
    pub fn sync_active_space_to_document(&mut self) {
        let model = self.session.current_layout == "Model";
        let sheet = self.layout_block_handle(&self.session.current_layout);
        let header = &mut self.session.document.header;
        header.show_model_space = model;
        if !model && !sheet.is_null() {
            header.paper_space_block_handle = sheet;
        }
        crate::entities::drawing_vars::set_saved_active_layout(&mut self.session.document, &self.session.current_layout);
    }

    /// Record the entered viewport (or the sheet, in paper space) as the
    /// current layout's last active viewport, which reopens it (#1670).
    pub fn sync_active_viewport_to_document(&mut self) {
        let Some(handle) = self.session.current_layout_object_handle() else {
            return;
        };
        let sheet = match self.session.document.objects.get(&handle) {
            Some(ObjectType::Layout(layout)) => {
                Self::layout_sheet_viewport_handle(&self.session.document, layout)
            }
            _ => return,
        };
        let active = self.session.active_viewport.unwrap_or(sheet);
        if let Some(ObjectType::Layout(layout)) = self.session.document.objects.get_mut(&handle) {
            layout.viewport = active;
        }
    }

    /// The model viewport the current layout was saved with entered: its
    /// last active viewport when that is an on viewport other than the sheet.
    pub fn saved_entered_viewport(&self) -> Option<Handle> {
        let handle = self.session.current_layout_object_handle()?;
        let Some(ObjectType::Layout(layout)) = self.session.document.objects.get(&handle) else {
            return None;
        };
        let viewport = layout.viewport;
        let sheet = Self::layout_sheet_viewport_handle(&self.session.document, layout);
        if viewport.is_null() || viewport == sheet {
            return None;
        }
        match self.session.document.get_entity(viewport) {
            Some(EntityType::Viewport(vp))
                if vp.common.owner_handle == layout.block_record && !vp.status.is_off =>
            {
                Some(viewport)
            }
            _ => None,
        }
    }

}

mod layout_paper;

impl Scene {
}

mod review_notes;
mod scale_list;
mod view_spacing;
mod view_templates;

impl Scene {
    /// True when a top-level entity must be omitted for a session-only object
    /// visibility command or an interactive replacement preview.
    pub fn entity_temporarily_hidden(&self, handle: Handle) -> bool {
        self.previews.preview_hidden.contains(&handle) || self.hidden_beside_grip_preview(handle)
    }

    /// The picture of a clipped image stays in view while a vertex of its
    /// boundary is dragged: the boundary is placed by what the picture shows.
    /// Its frame is drawn by the preview, as any dragged object's is.
    fn picture_hidden(&self, entity: &EntityType) -> bool {
        let handle = entity.common().handle;
        let clipped = matches!(entity, EntityType::RasterImage(image)
            if crate::entities::raster_image::image_clip_polygon(image).is_some());
        if clipped {
            self.hidden_beside_grip_preview(handle)
        } else {
            self.entity_temporarily_hidden(handle)
        }
    }

    /// [`Self::entity_temporarily_hidden`] for every reason but a grip drag.
    fn hidden_beside_grip_preview(&self, handle: Handle) -> bool {
        (self.session.visibility.object_isolation.hides(handle) && !self.session.is_revealed(handle))
            || self.previews.command_preview_hidden.contains(&handle)
            || self.session.visibility.mtext_editor_hidden == Some(handle)
            || self.session.visibility.refedit_hidden == Some(handle)
            || self.parametrics.hidden_dynamic_dimensions.contains(&handle)
            || self.review_note_hidden(handle)
    }

    /// Replace the command-owned source hide set and refresh only handles whose
    /// visibility changed. An empty slice restores every source on completion.
    pub fn set_command_preview_hidden(&mut self, handles: &[Handle]) {
        let desired: HashSet<_> = handles.iter().copied().collect();
        if desired == self.previews.command_preview_hidden {
            return;
        }
        let changes: Vec<_> = self
            .previews.command_preview_hidden
            .symmetric_difference(&desired)
            .copied()
            .map(|handle| (handle, ChangeKind::Modified))
            .collect();
        self.previews.command_preview_hidden = desired;
        if !changes.is_empty() {
            // Visibility is a scene concern. Normal edit bookkeeping can
            // regenerate table pictures, prune fields and solve associations.
            let epoch = GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
            if let Some(cache) = self.caches.dynamic_preview_cache.as_mut() {
                // Hiding the source for its overlay leaves the solve input intact.
                if cache.geometry_epoch == self.epochs.geometry_epoch {
                    cache.geometry_epoch = epoch;
                }
            }
            self.epochs.geometry_epoch = epoch;
            self.invalidate_projection_bounds();
            for (handle, _) in &changes {
                self.tessellation.tess_memo.borrow_mut().remove(handle);
                self.tessellation.resident_tess_memo.borrow_mut().remove(handle);
            }
            self.push_geometry_delta(epoch, changes, false);
        }
    }

    /// Hide only the source replaced by the MTEXT editor, independently from
    /// command previews and table-cell previews.
    pub fn set_mtext_editor_hidden(&mut self, handle: Option<Handle>) {
        if self.session.visibility.mtext_editor_hidden == handle {
            return;
        }
        let old = std::mem::replace(&mut self.session.visibility.mtext_editor_hidden, handle);
        self.refresh_single_hidden(old, handle);
    }

    /// Hide the reference REFEDIT checked out (`None` shows it again).
    pub fn set_refedit_hidden(&mut self, handle: Option<Handle>) {
        if self.session.visibility.refedit_hidden == handle {
            return;
        }
        self.caches.refedit_base.get_mut().take();
        let old = std::mem::replace(&mut self.session.visibility.refedit_hidden, handle);
        self.refresh_single_hidden(old, handle);
    }

    /// Redraw the entities a single-handle hide switched from `old` to `new`.
    fn refresh_single_hidden(&mut self, old: Option<Handle>, new: Option<Handle>) {
        let changes: Vec<_> = old
            .into_iter()
            .chain(new)
            .map(|h| (h, ChangeKind::Modified))
            .collect();
        if !changes.is_empty() {
            let epoch = GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
            self.epochs.geometry_epoch = epoch;
            self.invalidate_projection_bounds();
            for (h, _) in &changes {
                self.tessellation.tess_memo.borrow_mut().remove(h);
                self.tessellation.resident_tess_memo.borrow_mut().remove(h);
            }
            self.push_geometry_delta(epoch, changes, false);
        }
    }

    /// Set (or clear) the previewed entity that renders with the selection
    /// highlight without joining the real selection. Only refreshes the GPU
    /// xray overlay (no re-tessellation).
    pub fn set_hover_highlight(&mut self, handle: Option<Handle>) {
        if self.highlights.hover_highlight == handle {
            return;
        }
        // Selectable groups roll over as one unit, matching click selection.
        // Exclude already-selected members because they already contribute to
        // the overlay and remain in the selected colour.
        //
        // The raw expansion of the new hover is computed once and stored
        // (`hover_expanded`); the old → new comparison reuses the stored old
        // expansion instead of re-running the group scan a second time, and
        // `hover_highlight_handles` (every rendered frame) reads the stored
        // set too.
        let expanded = handle
            .map(|handle| self.handles_expanded_for_selectable_groups(&[handle]))
            .unwrap_or_default();
        // (A \ S) != (B \ S) iff (A Δ B) \ S is non-empty: same answer as
        // building both difference sets, without either allocation.
        let selected = &self.session.selection_set.selected;
        let changed = self
            .highlights
            .hover_expanded
            .symmetric_difference(&expanded)
            .any(|handle| !selected.contains(handle));
        self.highlights.hover_highlight = handle;
        self.highlights.hover_expanded = expanded;
        if changed {
            self.bump_hover();
        }
    }

    /// Handles that currently contribute the rollover colour. The stored hover
    /// remains the picked member for hit-test/UI bookkeeping; rendering uses
    /// the stored group expansion (`hover_expanded`) — no per-frame scan.
    pub fn hover_highlight_handles(&self) -> HashSet<Handle> {
        let mut handles = self.highlights.hover_expanded.clone();
        handles.extend(self.highlights.constraint_hover_highlights.iter().copied());
        handles.extend(self.highlights.box_hover_highlights.iter().copied());
        handles.extend(self.previews.filter_preview_highlights.iter().copied());
        handles.extend(self.previews.command_highlights.iter().copied());
        handles
    }

    /// Cached interaction sets for [`crate::scene::view`]'s `ViewportData`:
    /// `(selected handles, hover handles, selected signature)` keyed by the
    /// bit-encoded `(selection_generation, hover_generation)`. Per rendered
    /// frame per viewport this used to rebuild a fresh selected-set clone,
    /// expand the hover set and hash the selection — idle CPU that scaled
    /// with the selection size even when nothing moved. Cache invalidation
    /// rides the two generations: selection mutations, sub-segment picks and
    /// table-cell picks bump the selection generation; hover / marquee /
    /// constraint / filter sets bump the hover one.
    fn cached_viewport_interaction_sets(
        &self,
        show_interaction: bool,
    ) -> (
        std::sync::Arc<rustc_hash::FxHashSet<Handle>>,
        std::sync::Arc<rustc_hash::FxHashSet<Handle>>,
        u64,
    ) {
        let sel_key = self
            .session.selection_set.selection_generation
            .wrapping_mul(2)
            .wrapping_add(u64::from(!show_interaction));
        let hover_key = self
            .highlights.hover_generation
            .wrapping_mul(2)
            .wrapping_add(u64::from(!show_interaction));
        {
            let cache = self.tessellation.viewport_interaction_sets.borrow();
            if let Some((cached_sel, cached_hover, selected, hover, sig)) = cache.as_ref() {
                if *cached_sel == sel_key && *cached_hover == hover_key {
                    return (
                        std::sync::Arc::clone(selected),
                        std::sync::Arc::clone(hover),
                        *sig,
                    );
                }
            }
        }
        let selected = if show_interaction {
            let cells = self.session.table_cells_handle();
            self.session.selection_set.selected
                .iter()
                .copied()
                .filter(|handle| self.session.picked_segments(*handle).is_none())
                .filter(|handle| self.session.picked_parts(*handle).is_none())
                .filter(|handle| Some(*handle) != cells)
                .collect()
        } else {
            rustc_hash::FxHashSet::default()
        };
        let hover = if show_interaction {
            self.hover_highlight_handles()
        } else {
            rustc_hash::FxHashSet::default()
        };
        let sig = if show_interaction {
            self.selected_set_sig()
        } else {
            0
        };
        let selected = std::sync::Arc::new(selected);
        let hover = std::sync::Arc::new(hover);
        *self.tessellation.viewport_interaction_sets.borrow_mut() = Some((
            sel_key,
            hover_key,
            std::sync::Arc::clone(&selected),
            std::sync::Arc::clone(&hover),
            sig,
        ));
        (selected, hover, sig)
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub fn box_hover_highlights(&self) -> &HashSet<Handle> {
        &self.highlights.box_hover_highlights
    }

    /// Roll over everything a selection box still being drawn would catch,
    /// before the release commits it. An empty slice clears the preview.
    pub fn set_box_hover_highlights(&mut self, handles: &[Handle]) {
        self.set_box_hover_highlights_limited(handles, usize::MAX);
    }

    pub fn set_box_hover_highlights_limited(&mut self, handles: &[Handle], limit: usize) {
        // Over the limit the preview used to be dropped *entirely* — a huge
        // marquee gave no feedback at all (and expanding tens of thousands of
        // candidates per tick was pure waste). Cap to the limit instead,
        // sorted ascending by handle so the highlighted subset stays stable
        // across ticks instead of flickering with the hash-set order. Group
        // expansion can multiply the count, so the cap applies to the
        // expanded set too.
        let mut handles: Vec<Handle> = handles.to_vec();
        if handles.len() > limit {
            handles.sort_unstable_by_key(|handle| handle.value());
            handles.dedup();
            handles.truncate(limit);
        }
        let mut handles = if handles.is_empty() {
            HashSet::default()
        } else {
            self.handles_expanded_for_selectable_groups(&handles)
        };
        if handles.len() > limit {
            let mut ordered: Vec<Handle> = handles.iter().copied().collect();
            ordered.sort_unstable_by_key(|handle| handle.value());
            handles.clear();
            handles.extend(ordered[..limit].iter().copied());
        }
        if handles != self.highlights.box_hover_highlights {
            self.highlights.box_hover_highlights = handles;
            // Box preview only ever changes the marquee highlight; bumping the
            // selection generation would rebuild the committed selection's GPU
            // overlay on every ~16 ms tick.
            self.bump_hover();
        }
    }

    /// Highlight what a selection filter would find (#2611). Unlike the box
    /// preview, pointer moves don't clear it; an empty slice does.
    pub fn set_filter_preview_highlights(&mut self, handles: &[Handle]) {
        let handles: HashSet<Handle> = handles.iter().copied().collect();
        if handles != self.previews.filter_preview_highlights {
            self.previews.filter_preview_highlights = handles;
            self.bump_hover();
        }
    }

    /// Highlight what the running command points out; an empty slice clears it.
    pub fn set_command_highlights(&mut self, handles: &[Handle]) {
        if handles.len() == self.previews.command_highlights.len()
            && handles.iter().all(|handle| self.previews.command_highlights.contains(handle))
        {
            return;
        }
        self.previews.command_highlights = handles.iter().copied().collect();
        self.bump_hover();
    }

    pub fn set_constraint_hover_highlights(
        &mut self,
        references: &[crate::scene::parametric_constraints::ParametricRef],
    ) {
        let mut references = references.to_vec();
        references.dedup();
        if references == self.highlights.constraint_hover_refs {
            return;
        }

        let mut handles = HashSet::default();
        let mut wires = Vec::new();
        for reference in &references {
            let Some(segment) = reference.segment_index() else {
                handles.insert(reference.entity);
                continue;
            };
            let Some(entity) = self.session.document.get_entity(reference.entity) else {
                continue;
            };
            let Some(mut curve) = crate::entities::curve::entity_curve(entity) else {
                handles.insert(reference.entity);
                continue;
            };
            let Some(segment_curve) = curve.curve.segments().into_iter().nth(segment) else {
                continue;
            };
            curve.curve = segment_curve;
            let mut wire = WireModel::solid_f64(
                format!("{}constraint-segment:{}:{segment}", WireModel::HALO_PREFIX, reference.entity.value()),
                curve.tessellate(8.0),
                WireModel::hover(),
                false,
            );
            wire.set_fixed_screen_width(2.0);
            wires.push(wire);
        }

        self.highlights.constraint_hover_refs = references;
        self.highlights.constraint_hover_highlights = handles;
        self.highlights.constraint_hover_wires = wires;
        self.bump_hover();
    }

    /// Keep the current selection visible and temporarily filter every other
    /// top-level object. Block-definition children are intentionally not added
    /// here: an isolated INSERT remains a complete visible block instance.
    pub fn isolate_selected(&mut self) {
        if self.session.selection_set.selected.is_empty() {
            return;
        }
        let keep = self.session.selection_set.selected.clone();
        let active_block = self.interaction_block_handle();
        let hidden = &self.session.visibility.object_isolation.hidden;
        let should_hide = |handle: Handle| !handle.is_null() && !keep.contains(&handle) && !hidden.contains(&handle);

        let hide = if active_block.is_null() || self.entity_block_map().is_empty() {
            // Imported files can omit ownership entirely. Preserve the same
            // legacy admission rule as rendering when no reverse map exists.
            self.session.document.entities()
                .filter_map(|entity| {
                    let common = entity.common();
                    (should_hide(common.handle) && self.belongs_to_visible_block(
                        common.handle, common.owner_handle, active_block,
                    )).then_some(common.handle)
                })
                .collect::<Vec<_>>()
        } else {
            let record = self.session.document.block_records.iter()
                .find(|record| record.handle == active_block);
            let listed = record.map_or(&[][..], |record| record.entity_handles.as_slice());
            let members = self.block_members();
            let owned = members.1.get(&active_block).map_or(&[][..], Vec::as_slice);
            let mut hide = HashSet::default();
            for &handle in owned {
                if should_hide(handle) && self.session.document.get_entity(handle).is_some_and(|entity| {
                    entity.common().owner_handle == active_block || listed.is_empty()
                }) {
                    hide.insert(handle);
                }
            }
            for &handle in listed {
                if should_hide(handle) && self.session.document.get_entity(handle).is_some_and(|entity| {
                    entity.common().owner_handle.is_null()
                }) {
                    hide.insert(handle);
                }
            }
            hide.into_iter().collect()
        };
        self.session.visibility.object_isolation.hidden.extend(hide.iter().copied());
        self.session.visibility.object_isolation.keep = Some(keep);
        self.publish_object_visibility(hide, true);
    }

    /// Temporarily hide the current selection without changing any entity
    /// property in the document.
    pub fn hide_selected(&mut self) {
        if self.session.selection_set.selected.is_empty() {
            return;
        }
        let hidden = &mut self.session.visibility.object_isolation.hidden;
        let changed = self.session.selection_set.selected.iter().copied()
            .filter(|handle| hidden.insert(*handle))
            .collect();
        self.session.selection_set.selected.clear();
        self.session.selection_set.selected_order.clear();
        self.session.bump_selection_set();
        self.publish_object_visibility(changed, true);
    }

    /// Show only the requested objects hidden by HIDEOBJECTS. During isolation,
    /// leave the isolate filter in place.
    pub fn unhide_objects(&mut self, handles: &[Handle]) -> usize {
        if self.session.visibility.object_isolation.keep.is_some() {
            return 0;
        }
        let hidden = &mut self.session.visibility.object_isolation.hidden;
        let changed: Vec<_> = handles.iter().copied().filter(|handle| hidden.remove(handle)).collect();
        let count = changed.len();
        self.publish_object_visibility(changed, false);
        count
    }

    /// Clear every session-only object visibility filter.
    pub fn end_isolation(&mut self) {
        let state = std::mem::take(&mut self.session.visibility.object_isolation);
        self.publish_object_visibility(state.hidden.into_iter().collect(), false);
    }

    /// Restore session visibility from undo or redo using the same redraw path.
    pub fn restore_object_isolation(&mut self, state: &ObjectIsolationState) {
        let old = &self.session.visibility.object_isolation.hidden;
        let only_hides = old.is_subset(&state.hidden);
        let changed = old.symmetric_difference(&state.hidden).copied().collect();
        self.session.visibility.object_isolation = state.clone();
        self.publish_object_visibility(changed, only_hides);
    }

    fn publish_object_visibility(&mut self, handles: Vec<Handle>, only_hides: bool) {
        if handles.is_empty() {
            return;
        }
        // Constraint glyph placement reads the same session visibility gate.
        self.bump_constraints_epoch();
        let changes = handles.into_iter().map(|handle| (handle, ChangeKind::Modified)).collect();
        self.publish_visibility_delta(changes, only_hides.then(Vec::new));
    }

    /// Top-level objects of the current space that the drawing itself saves
    /// as invisible (`EntityCommon::invisible`, DXF 60) — e.g. objects another
    /// CAD program hid with HIDEOBJECTS and wrote to the file. Only objects
    /// owned by the space count: inside block definitions (and in the block
    /// editor) the flag drives dynamic-block visibility states.
    pub fn persisted_hidden_objects(&self) -> Vec<Handle> {
        if self.block_edit.block_edit_block.is_some() {
            return Vec::new();
        }
        let space = self.interaction_block_handle();
        if space.is_null() {
            return Vec::new();
        }
        self.session.document
            .entities()
            .filter(|entity| {
                let common = entity.common();
                common.invisible
                    && !common.handle.is_null()
                    && self.belongs_to_visible_block(common.handle, common.owner_handle, space)
            })
            .map(|entity| entity.common().handle)
            .collect()
    }

    /// True when UNISOLATEOBJECTS has something to show: a session filter
    /// from ISOLATEOBJECTS / HIDEOBJECTS, or objects saved as invisible in
    /// the current space.
    pub fn has_hidden_objects(&self) -> bool {
        if self.session.visibility.object_isolation.is_active() {
            return true;
        }
        let space = if self.block_edit.block_edit_block.is_some() {
            Handle::NULL
        } else {
            self.interaction_block_handle()
        };
        if let Some((epoch, cached_space, any)) = self.caches.persisted_hidden_cache.get() {
            if cached_space == space {
                if epoch == self.epochs.geometry_epoch {
                    return any;
                }
                // The status bar asks on every frame and the answer is a
                // scan of every object in the space. Fold the edits since
                // the cached answer instead where they cannot change it:
                // with no hidden object before, only an edited object that
                // is now hidden can make one; with one before, only adds
                // leave it standing. Anything else scans again.
                if let Some(changes) = self.replay_since(epoch) {
                    let unchanged = if any {
                        changes
                            .iter()
                            .all(|(_, kind)| matches!(kind, ChangeKind::Added))
                    } else {
                        changes.iter().all(|(handle, _)| {
                            self.session.document
                                .get_entity(*handle)
                                .is_none_or(|entity| !entity.common().invisible)
                        })
                    };
                    if unchanged {
                        self.caches.persisted_hidden_cache
                            .set(Some((self.epochs.geometry_epoch, space, any)));
                        return any;
                    }
                }
            }
        }
        let any = !self.persisted_hidden_objects().is_empty();
        self.caches.persisted_hidden_cache
            .set(Some((self.epochs.geometry_epoch, space, any)));
        any
    }

    /// Clear the saved invisible flag of every object
    /// [`Self::persisted_hidden_objects`] reports. Returns each changed
    /// object's previous state for undo.
    pub fn show_persisted_hidden_objects(&mut self) -> Vec<(Handle, Arc<EntityType>)> {
        let mut originals = Vec::new();
        for handle in self.persisted_hidden_objects() {
            let Some(original) = self.session.document.get_entity_arc(handle) else {
                continue;
            };
            if let Some(entity) = self.session.document.get_entity_mut(handle) {
                entity.common_mut().invisible = false;
                originals.push((handle, original));
            }
        }
        let changes: Vec<_> = originals
            .iter()
            .map(|(handle, _)| (*handle, ChangeKind::Modified))
            .collect();
        if !changes.is_empty() {
            self.bump_constraints_epoch();
            self.bump_entities(&changes);
        }
        originals
    }

    /// A newly opened/replaced document starts with no session visibility.
    /// Persisted `EntityCommon::invisible` values stay untouched and continue
    /// to serve file/dynamic-block visibility. Covers LAYWALK too: the walk
    /// is a session override, never a drawing property.
    pub fn reset_transient_visibility(&mut self) {
        self.session.visibility.block_visibility_reveal = false;
        self.session.visibility.object_isolation = ObjectIsolationState::default();
        self.session.visibility.revealed.clear();
        self.session.visibility.layer_walk = LayerWalkState::default();
        self.previews.preview_hidden.clear();
        self.previews.command_preview_hidden.clear();
        self.session.visibility.mtext_editor_hidden = None;
        self.session.visibility.refedit_hidden = None;
        self.clear_refedit_placements();
        // What else names objects by handle: the next drawing can have the
        // same handles for other objects (#5965).
        self.session.visibility.visibility_states.clear();
        self.session.visibility.reference_only = Default::default();
        self.session.visibility.attached_graphics = Default::default();
        self.session.visibility.raised = Default::default();
        self.session.visibility.text_halos = Default::default();
        self.session.erased_dictionaries.clear();
        self.session.native_edits.forget(self.epochs.document_epoch());
        self.caches.refedit_base.get_mut().take();
    }

    /// First content viewport handle in the current layout, used as fallback target
    /// when no viewport is active or explicitly selected.
    fn first_viewport_handle(&self) -> Option<Handle> {
        if self.session.current_layout == "Model" {
            return None;
        }
        let layout_block = self.current_layout_block_handle();
        if layout_block.is_null() {
            return None;
        }
        self.session.document.entities().find_map(|e| {
            if let EntityType::Viewport(vp) = e {
                if self.is_content_viewport_in_layout(vp, layout_block) {
                    return Some(vp.common.handle);
                }
            }
            None
        })
    }

    fn target_viewport_handle(&self) -> Option<Handle> {
        if self.session.current_layout == "Model" {
            return None;
        }
        self.session.active_viewport
            .filter(|handle| {
                matches!(
                    self.session.document.get_entity(*handle),
                    Some(EntityType::Viewport(_))
                )
            })
            .or_else(|| {
                self.session.selection_set.selected.iter().copied().find(|handle| {
                    matches!(
                        self.session.document.get_entity(*handle),
                        Some(EntityType::Viewport(_))
                    ) && !self.is_sheet_viewport_handle(*handle)
                })
            })
            .or_else(|| self.first_viewport_handle())
    }

    /// Whether `handle` is a layout's own sheet viewport. A viewport of the
    /// current layout is compared with the sheet kept with that layout's
    /// viewports, not looked up among all the drawing's objects: the picked
    /// viewport is asked about on every frame.
    pub fn is_sheet_viewport_handle(&self, handle: Handle) -> bool {
        let Some(EntityType::Viewport(viewport)) = self.session.document.get_entity(handle) else {
            return false;
        };
        if self.session.current_layout != "Model" {
            let (layout_block, sheet, _) = self.paper_viewport_handles();
            if sheet.is_valid() && viewport.common.owner_handle == layout_block {
                return handle == sheet;
            }
        }
        Self::is_sheet_viewport(&self.session.document, viewport)
    }

    fn explicit_viewport_handle(&self) -> Option<Handle> {
        if self.session.current_layout == "Model" {
            return None;
        }
        self.session.active_viewport
            .filter(|handle| {
                matches!(
                    self.session.document.get_entity(*handle),
                    Some(EntityType::Viewport(_))
                )
            })
            .or_else(|| {
                self.session.selection_set.selected.iter().copied().find(|handle| {
                    matches!(
                        self.session.document.get_entity(*handle),
                        Some(EntityType::Viewport(_))
                    ) && !self.is_sheet_viewport_handle(*handle)
                })
            })
    }

    /// [`document::Document::extension_dictionary_handle`], remembered until
    /// the geometry or the object count changes.
    pub fn extension_dictionary_cached(&self, owner: Handle) -> Option<Handle> {
        let key = (self.epochs.geometry_epoch, self.session.document.objects.len());
        {
            let cache = self.caches.ext_dict_cache.borrow();
            if cache.0 == key {
                if let Some(found) = cache.1.get(&owner) {
                    return *found;
                }
            }
        }
        let found = self.session.document.extension_dictionary_handle(owner);
        let mut cache = self.caches.ext_dict_cache.borrow_mut();
        if cache.0 != key {
            cache.0 = key;
            cache.1.clear();
        }
        cache.1.insert(owner, found);
        found
    }

    /// [`document::Document::xrecord`] through
    /// [`Self::extension_dictionary_cached`].
    pub fn xrecord_cached(&self, owner: Handle, key: &str) -> Option<&document::objects::XRecord> {
        let dictionary = self.extension_dictionary_cached(owner)?;
        let record = match self.session.document.objects.get(&dictionary)? {
            ObjectType::Dictionary(dictionary) => dictionary.get(key)?,
            _ => return None,
        };
        match self.session.document.objects.get(&record)? {
            ObjectType::XRecord(record) => Some(record),
            _ => None,
        }
    }

    /// Handles of every `Scale` object in the drawing (temporary ones
    /// included), without scanning the whole object table on every call.
    pub fn scale_object_handles(&self) -> Arc<Vec<Handle>> {
        let key = (
            self.epochs.geometry_epoch,
            self.epochs.scale_epoch,
            self.session.document.objects.len(),
        );
        if let Some((cached_key, handles)) = self.caches.scale_handle_cache.borrow().as_ref() {
            if *cached_key == key
                && handles.iter().all(|h| {
                    matches!(self.session.document.objects.get(h), Some(ObjectType::Scale(_)))
                })
            {
                return Arc::clone(handles);
            }
        }
        let handles: Vec<Handle> = self
            .session.document
            .objects
            .iter()
            .filter_map(|(handle, object)| matches!(object, ObjectType::Scale(_)).then_some(*handle))
            .collect();
        // Handle order, not the object map's hash order: scales with the same
        // factor ("1:1" and "1'-0\" = 1'-0\"") tie in the nearest-scale pick,
        // and the hash order made a reopened drawing show the other name.
        let mut handles = handles;
        handles.sort_unstable();
        let handles = Arc::new(handles);
        *self.caches.scale_handle_cache.borrow_mut() = Some((key, Arc::clone(&handles)));
        handles
    }

    /// The drawing's `Scale` objects, in handle order.
    pub fn scale_objects(&self) -> impl Iterator<Item = (Handle, &document::objects::Scale)> + '_ {
        let handles = self.scale_object_handles();
        (0..handles.len()).filter_map(move |i| {
            let handle = handles[i];
            match self.session.document.objects.get(&handle) {
                Some(ObjectType::Scale(scale)) => Some((handle, scale)),
                _ => None,
            }
        })
    }

    pub fn viewport_scale_handle(&self, viewport: Handle) -> Option<Handle> {
        self.stored_viewport_scale(viewport)
            .or_else(|| self.nearest_viewport_scale(self.viewport_effective_scale(viewport)?))
    }

    fn stored_viewport_scale(&self, viewport: Handle) -> Option<Handle> {
        self.xrecord_cached(viewport, "ASDK_XREC_ANNOTATION_SCALE_INFO")
            .and_then(|record| record.annotation_scale_handle())
            .filter(|handle| matches!(self.session.document.objects.get(handle), Some(ObjectType::Scale(_))))
    }

    fn nearest_viewport_scale(&self, factor: f64) -> Option<Handle> {
        self.scale_objects()
            .filter_map(|(handle, scale)| {
                (!scale.is_temporary)
                    .then(|| (handle, (self.effective_scale_factor(scale) - factor).abs()))
            })
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(handle, _)| handle)
    }

    /// A viewport without an explicit CANNOSCALE infers it from its saved
    /// magnification. Free zoom must not switch annotation representations
    /// or rebuild all references as the camera crosses a named scale.
    fn keep_annotation_scale_for_zoom(&mut self, viewport: Handle, new_height: f64) {
        let Some(EntityType::Viewport(vp)) = self.session.document.get_entity(viewport) else {
            return;
        };
        if vp.status.locked
            || !new_height.is_finite()
            || new_height <= 1e-9
            || new_height == vp.view_height
            || self.stored_viewport_scale(viewport).is_some()
        {
            return;
        }
        let current = vp_effective_scale(vp.custom_scale, vp.view_height, vp.height);
        let Some(scale) = self.nearest_viewport_scale(current) else {
            return;
        };
        // Leave the document's representation alone while the inference
        // still yields the same answer. A named scale command remains explicit.
        if self.nearest_viewport_scale(vp.height / new_height) != Some(scale) {
            self.session.document.set_viewport_annotation_scale(viewport, scale);
        }
    }

    /// The name of the annotation scale a viewport shows its annotative
    /// objects at.
    pub fn viewport_annotation_scale_name(&self, viewport: Handle) -> Option<String> {
        match self
            .session.document
            .objects
            .get(&self.viewport_scale_handle(viewport)?)
        {
            Some(ObjectType::Scale(scale)) => Some(scale.name.clone()),
            _ => None,
        }
    }

    fn viewport_annotation_multiplier(&self, viewport: Handle) -> f32 {
        self.viewport_scale_handle(viewport)
            .and_then(|handle| match self.session.document.objects.get(&handle) {
                Some(ObjectType::Scale(scale)) => Some(scale.inverse_factor() as f32),
                _ => None,
            })
            .unwrap_or(self.display_settings.annotation_scale)
    }

    pub fn displayed_annotation_scale_name(&self) -> String {
        if self.session.current_layout == "Model" {
            return self.session.document.header.current_annotation_scale.clone();
        }
        // Same viewport the pill number comes from (active → selected →
        // first-content fallback), so label, number and badge always describe
        // one viewport (#48). Degenerate case: with zero Scale objects the
        // name falls back to paper/"1:1" while the number stays factual.
        // The render paths use displayed_annotation_scale_HANDLE, which stays
        // explicit-only — untouched by this fix.
        self.target_viewport_handle()
            .and_then(|viewport| self.viewport_scale_handle(viewport))
            .and_then(|handle| match self.session.document.objects.get(&handle) {
                Some(ObjectType::Scale(scale)) => Some(scale.name.clone()),
                _ => None,
            })
            .or_else(|| {
                self.session.paper_annotation_scale_handle().and_then(|handle| {
                    match self.session.document.objects.get(&handle) {
                        Some(ObjectType::Scale(scale)) => Some(scale.name.clone()),
                        _ => None,
                    }
                })
            })
            .unwrap_or_else(|| "1:1".to_string())
    }

    /// Viewports owned by the layout, including its sheet viewport. ALL in
    /// VPLAYER includes both and can reuse the cached ownership index.
    pub fn owned_layout_viewport_handles(&self) -> Vec<Handle> {
        let layout = self.current_layout_block_handle();
        let members = self.block_members();
        members.1.get(&layout).into_iter().flatten().copied()
            .filter(|handle| matches!(
                self.session.document.get_entity(*handle),
                Some(EntityType::Viewport(vp)) if vp.common.owner_handle == layout
            ))
            .collect()
    }

    /// Content viewports only, excluding the layout's own sheet viewport. The
    /// sheet is told by the layout's stored order, not by its number: some
    /// drawings number it 2 and a viewport onto the model 1.
    pub fn layout_viewport_handles(&self) -> Vec<Handle> {
        let layout_block = self.current_layout_block_handle();
        self.session.document
            .entities()
            .filter_map(|entity| match entity {
                EntityType::Viewport(vp) if self.is_content_viewport_in_layout(vp, layout_block) => {
                    Some(vp.common.handle)
                }
                _ => None,
            })
            .collect()
    }

    /// The effective paper-to-model scale (paper units per model unit) that
    /// `viewport` is displaying at right now.
    pub fn viewport_effective_scale(&self, viewport: Handle) -> Option<f64> {
        let EntityType::Viewport(vp) = self.session.document.get_entity(viewport)? else {
            return None;
        };
        Some(crate::scene::vp_effective_scale(
            vp.custom_scale,
            vp.view_height,
            vp.height,
        ))
    }

    /// Display name of the named scale object driving `viewport`, if any.
    pub fn viewport_display_scale_name(&self, viewport: Handle) -> Option<String> {
        let scale_handle = self.viewport_scale_handle(viewport)?;
        match self.session.document.objects.get(&scale_handle) {
            Some(ObjectType::Scale(scale)) => Some(scale.name.clone()),
            _ => None,
        }
    }

    pub fn set_viewport_scale_named(&mut self, name: &str) -> Option<Handle> {
        let viewport = self.scale_target_viewport()?;
        self.set_viewport_scale_named_for(viewport, name)
    }

    /// The viewport a scale picked from the list applies to: the active or a
    /// selected one, else the layout's only viewport. With several and none
    /// picked there is none, so no viewport changes behind the user's back.
    pub fn scale_target_viewport(&self) -> Option<Handle> {
        self.explicit_viewport_handle().or_else(|| {
            let (_, _, content) = self.paper_viewport_handles();
            match content.as_slice() {
                [only] => Some(*only),
                _ => None,
            }
        })
    }

    pub fn set_viewport_scale_named_for(&mut self, viewport: Handle, name: &str) -> Option<Handle> {
        // A viewport scale is for a viewport onto the model. The sheet's own
        // viewport shows the paper, and the scale it stores decides which
        // annotative objects on the sheet show.
        if self.is_sheet_viewport_handle(viewport) {
            return None;
        }
        let scale_handle = self.scale_handle_ensuring(name)?;

        // Honor legacy standard ratios without converting custom/file ratios twice.
        let factor = match self.session.document.objects.get(&scale_handle) {
            Some(ObjectType::Scale(scale)) => self.effective_scale_factor(scale),
            _ => return None,
        };

        let locked = matches!(
            self.session.document.get_entity(viewport),
            Some(EntityType::Viewport(vp)) if vp.status.locked
        );

        if locked || factor <= 1.0e-9 {
            return None;
        }
        self.scale_viewport(viewport, factor, Some(scale_handle))
            .then_some(scale_handle)
    }

    /// Scale `viewport` to `factor` paper units per model unit, locked or not,
    /// with `annotation` as its annotation scale when there is one.
    fn scale_viewport(
        &mut self,
        viewport: Handle,
        factor: f64,
        annotation: Option<Handle>,
    ) -> bool {
        if let Some(EntityType::Viewport(vp)) = self.session.document.get_entity_mut(viewport) {
            vp.custom_scale = factor;
            vp.view_height = vp.height / factor;
        } else {
            return false;
        }

        if let Some(scale_handle) = annotation {
            self.session
                .document
                .set_viewport_annotation_scale(viewport, scale_handle);
        }

        // Viewport scale changed: the dimensions drawn on the sheet
        // through it measure the same model geometry at a new paper
        // size and have to be re-placed.
        self.notify_viewport_changed(viewport);
        // What follows the viewport's scale is keyed on it (its wire set by
        // annotation scale, its fills and images by scale handle, PSLTSCALE
        // in a uniform): name the viewport alone. Dropping every resident set
        // and every memo re-tessellated the whole model for each viewport.
        self.bump_entities(&[(viewport, ChangeKind::Modified)]);
        true
    }

    /// Scale the active viewport to `factor` paper units per model unit
    /// (ZOOM nXP). A named scale of that factor is linked as its annotation
    /// scale; otherwise the viewport keeps a custom scale.
    pub fn set_viewport_scale_factor(&mut self, factor: f64) -> bool {
        let Some(viewport) = self.explicit_viewport_handle() else {
            return false;
        };
        self.set_viewport_scale_factor_for(viewport, factor)
    }

    /// Scale `viewport` to `factor` paper units per model unit, as
    /// [`Self::set_viewport_scale_factor`] does for the active one.
    pub fn set_viewport_scale_factor_for(&mut self, viewport: Handle, factor: f64) -> bool {
        if self.is_sheet_viewport_handle(viewport) {
            return false;
        }
        let named = self
            .session.document
            .objects
            .values()
            .find_map(|object| match object {
                ObjectType::Scale(scale)
                    if !scale.is_temporary
                        && (self.effective_scale_factor(scale) - factor).abs()
                            <= 1.0e-9 * factor.max(1.0) =>
                {
                    Some(scale.name.clone())
                }
                _ => None,
            });
        if let Some(name) = named {
            return self.set_viewport_scale_named_for(viewport, &name).is_some();
        }
        match self.session.document.get_entity_mut(viewport) {
            Some(EntityType::Viewport(vp)) if !vp.status.locked && factor > 1.0e-9 => {
                vp.custom_scale = factor;
                vp.view_height = vp.height / factor;
            }
            _ => return false,
        }
        self.notify_viewport_changed(viewport);
        // What follows the viewport's scale is keyed on it (its wire set by
        // annotation scale, its fills and images by scale handle, PSLTSCALE
        // in a uniform): name the viewport alone. Dropping every resident set
        // and every memo re-tessellated the whole model for each viewport.
        self.bump_entities(&[(viewport, ChangeKind::Modified)]);
        true
    }

    pub fn viewport_annotation_scale_synced(&self) -> Option<bool> {
        // Same viewport as the pill number and label (#48).
        let viewport = self.target_viewport_handle()?;
        let EntityType::Viewport(vp) = self.session.document.get_entity(viewport)? else {
            return None;
        };

        let scale = self.viewport_scale_handle(viewport)?;
        let ObjectType::Scale(scale) = self.session.document.objects.get(&scale)? else {
            return None;
        };

        let effective = vp_effective_scale(vp.custom_scale, vp.view_height, vp.height);

        let expected = self.effective_scale_factor(scale);

        Some((effective - expected).abs() <= 1.0e-6 * expected.max(1.0))
    }
    pub fn sync_viewport_annotation_scale(&mut self) -> bool {
        // Same fallback as the pill and the displayed scale name: an active
        // viewport wins, then a picked one, then the first with content.
        let Some(viewport) = self
            .target_viewport_handle()
            .filter(|viewport| !self.is_sheet_viewport_handle(*viewport))
        else {
            return false;
        };
        let Some(scale_handle) = self.viewport_scale_handle(viewport) else {
            return false;
        };
        let factor = match self.session.document.objects.get(&scale_handle) {
            Some(ObjectType::Scale(scale)) => self.effective_scale_factor(scale),
            _ => return false,
        };
        let Some(EntityType::Viewport(vp)) = self.session.document.get_entity_mut(viewport) else {
            return false;
        };
        if vp.status.locked || factor <= 1.0e-9 {
            return false;
        }
        vp.custom_scale = factor;
        vp.view_height = vp.height / factor;
        self.session.document
            .set_viewport_annotation_scale(viewport, scale_handle);
        // Viewport scale changed: the dimensions drawn on the sheet
        // through it measure the same model geometry at a new paper
        // size and have to be re-placed.
        self.notify_viewport_changed(viewport);
        // What follows the viewport's scale is keyed on it (its wire set by
        // annotation scale, its fills and images by scale handle, PSLTSCALE
        // in a uniform): name the viewport alone. Dropping every resident set
        // and every memo re-tessellated the whole model for each viewport.
        self.bump_entities(&[(viewport, ChangeKind::Modified)]);
        true
    }

    /// Sorted list of layout names: "Model" first, then paper layouts by tab order.
    pub fn layout_names(&self) -> Vec<String> {
        let mut names = vec!["Model".to_string()];
        // Deduplicate by name: prefer the entry with a non-null block_record (the
        // real layout from the file) over the default placeholder created by
        // Document::new().
        let mut by_name: rustc_hash::FxHashMap<String, (i16, Handle)> = Default::default();
        for obj in self.session.document.objects.values() {
            if let ObjectType::Layout(l) = obj {
                if l.name == "Model" || l.name.is_empty() {
                    continue;
                }
                let entry = by_name
                    .entry(l.name.clone())
                    .or_insert((l.tab_order, l.block_record));
                if entry.1.is_null() && !l.block_record.is_null() {
                    *entry = (l.tab_order, l.block_record);
                }
            }
        }
        let mut paper: Vec<(i16, String)> = by_name
            .into_iter()
            .map(|(name, (order, _))| (order, name))
            .collect();
        paper.sort_by_key(|(order, _)| *order);
        names.extend(paper.into_iter().map(|(_, n)| n));
        names
    }

    pub fn bump_layout_epoch(&mut self) {
        self.epochs.layout_epoch += 1;
    }

    pub fn cached_layout_names(&self) -> std::sync::Arc<Vec<String>> {
        if let Some((epoch, names)) = self.caches.layout_names_cache.borrow().as_ref() {
            if *epoch == self.epochs.layout_epoch {
                return std::sync::Arc::clone(names);
            }
        }
        let names = std::sync::Arc::new(self.layout_names());
        *self.caches.layout_names_cache.borrow_mut() =
            Some((self.epochs.layout_epoch, std::sync::Arc::clone(&names)));
        names
    }

    pub fn bump_scale_epoch(&mut self) {
        self.epochs.scale_epoch += 1;
    }

    /// Current parametric-constraint-set epoch (cache key input for the
    /// memoised `cached_glyph_placements` accessor).
    #[allow(dead_code)]
    pub fn constraints_epoch(&self) -> u64 {
        self.parametrics.constraints_epoch
    }

    /// Drops the named parameters in `names` that no constraint drives any more.
    ///
    /// A parameter declared by a constraint goes with that constraint, but a
    /// name any constraint set still drives stays. The scan spans every set
    /// because a block set may name a drawing-level parameter. Names that only
    /// formulas read are not consulted, so the rule errs toward keeping.
    pub fn drop_unread_named_parameters(&mut self, names: Vec<String>) {
        // Constraint cleanup must preserve a source read by a property,
        // including a source used through a derived parameter.
        if names.is_empty() {
            return;
        }
        let readers: Vec<_> = crate::entities::property_link::drawing_links(&self.session.document)
            .map(|(_, link)| link.name)
            .collect();
        let unread: Vec<String> = names
            .into_iter()
            .filter(|name| {
                !readers
                    .iter()
                    .any(|source| self.named_parameters().depends_on(source, name))
            })
            .filter(|name| {
                !self
                    .session.parametric_constraints
                    .iter()
                    .flat_map(|set| set.constraints.iter())
                    .any(|constraint| {
                        matches!(
                            &constraint.driving_param,
                            Some(crate::scene::named_parameters::DrivingValue::Named(used))
                                if used == name
                        )
                    })
            })
            .collect();
        if unread.is_empty() {
            return;
        }
        self.session.record_undo_named_parameters_before();
        for name in &unread {
            self.named_parameters_mut().remove(name);
        }
    }

    /// Carries the constraints on an edited object over to the pieces they
    /// were put on, before the solve that follows the edit reads them. Hand
    /// the result to [`Self::drop_constraint_leftovers`] once the edit is in
    /// the drawing.
    pub fn follow_constraint_edit(
        &mut self,
        old: &EntityType,
        new: &EntityType,
    ) -> ConstraintLeftovers {
        let handle = old.common().handle;
        let cut = self.parametrics.edit_cuts_ends;
        let mut leftovers = ConstraintLeftovers::default();
        for index in 0..self.session.parametric_constraints.len() {
            let set = &self.session.parametric_constraints[index];
            if set.constraints_referencing(handle).next().is_none() {
                continue;
            }
            let mut followed = set.clone();
            let Some(removed) = followed.follow_edit(handle, old, new, cut) else {
                continue;
            };
            let before = std::mem::replace(&mut self.session.parametric_constraints[index], followed);
            self.record_undo_parametric_constraints_before(before.scope, before);
            for (constraint, dimension) in removed {
                leftovers.dimensions.extend(dimension);
                if let Some(named_parameters::DrivingValue::Named(name)) = constraint.driving_param {
                    leftovers.parameters.push(name);
                }
            }
            self.bump_constraints_epoch();
        }
        leftovers
    }

    /// Erases the dimensions and parameters of the constraints an edit took out.
    pub fn drop_constraint_leftovers(&mut self, leftovers: ConstraintLeftovers) {
        if !leftovers.dimensions.is_empty() {
            self.erase_constraint_owned(&leftovers.dimensions);
        }
        self.drop_unread_named_parameters(leftovers.parameters);
    }

    /// Invalidate constraint-glyph consumers. Call on EVERY mutation of the
    /// constraint set or its visibility overrides — a missed bump serves
    /// stale glyphs.
    pub fn bump_constraints_epoch(&mut self) {
        self.parametrics.constraints_epoch += 1;
    }

    pub fn cached_scale_picker_list(&self) -> std::sync::Arc<Vec<(String, f32, f64)>> {
        let factor = self.default_scale_unit_factor();
        let imperial = self.session.prefers_imperial_scales();
        let current = self.session.document.header.current_annotation_scale.clone();
        if let Some((epoch, cached_factor, cached_imperial, cached_current, list)) =
            self.caches.scale_picker_cache.borrow().as_ref()
        {
            if *epoch == self.epochs.scale_epoch
                && *cached_factor == factor
                && *cached_imperial == imperial
                && *cached_current == current
            {
                return std::sync::Arc::clone(list);
            }
        }
        let list = std::sync::Arc::new(self.scale_picker_list());
        *self.caches.scale_picker_cache.borrow_mut() = Some((
            self.epochs.scale_epoch,
            factor,
            imperial,
            current,
            std::sync::Arc::clone(&list),
        ));
        list
    }

    pub fn bump_ucs_epoch(&mut self) {
        self.epochs.ucs_epoch += 1;
    }

    /// Named-UCS names for the ViewCube picker, memoised behind `ucs_epoch`
    /// (#34, mirrors `cached_layout_names`). Same empty-name filter the view
    /// blocks used when building the list inline every frame.
    pub fn cached_ucs_names(&self) -> std::sync::Arc<[String]> {
        if let Some((epoch, names)) = self.caches.ucs_names_cache.borrow().as_ref() {
            if *epoch == self.epochs.ucs_epoch {
                return std::sync::Arc::clone(names);
            }
        }
        let names: std::sync::Arc<[String]> = self
            .session.document
            .ucss
            .iter()
            .map(|u| u.name.clone())
            .filter(|n| !n.is_empty())
            .collect::<Vec<_>>()
            .into();
        *self.caches.ucs_names_cache.borrow_mut() = Some((self.epochs.ucs_epoch, std::sync::Arc::clone(&names)));
        names
    }

    /// Wire set for the Model layout, shared by every tile.
    ///
    /// The model wire geometry is **camera-independent**, so it is tessellated
    /// in full (un-culled, fixed detail) once per geometry epoch, held resident
    /// (`model_static_wires`), and returned for any camera/tile. A pan/zoom only
    /// changes the view uniform — the GPU re-draws the same buffer, with no
    /// frustum cull, no zoom LOD, and no re-tessellation/re-upload on camera
    /// moves. The per-tile camera args are unused (kept for call-site symmetry
    /// with the paper-space wire sources).
    #[doc(hidden)]
    pub fn model_tile_wires_arc(
        &self,
        _tile_idx: usize,
        _cam: &Camera,
        _cam_aspect: f32,
        _tile_pixel_height: f32,
    ) -> WireSet {
        // In a BEDIT block editor the resident set is the edited block's own
        // (block-local) entities; otherwise model space. (#261)
        let block = self
            .block_edit.block_edit_block
            .unwrap_or_else(|| self.model_space_block_handle());
        let scale = crate::scene::annotative::scale_handle_by_name(
            &self.session.document,
            &self.session.document.header.current_annotation_scale,
        );
        self.resident_wires_for(&self.view_spec(block, None, scale, None, None))
    }
}

mod grip_snap;
pub use grip_snap::GripSnapCache;
mod resident_wires;
pub use resident_wires::IDLE_CPU_VIEW_BUDGET;

/// What [`Scene::tessellation_context`] resolves: the background colour, the
/// annotation scale and its handle, the block cache, and whether the layout
/// is a paper layout.
type TessellationContext = (
    [f32; 4],
    f32,
    Option<Handle>,
    std::cell::OnceCell<Arc<cache::block_cache::BlockCache>>,
    bool,
);

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    /// How many times this thread resolved a tessellation context.
    pub static TESSELLATION_CONTEXTS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

impl Scene {
    /// Cached tessellation of the current layout block's paper-space entities,
    /// shared by `entity_wires_arc()` and the GPU sheet viewport. A thin
    /// "dressing" layer over the unified resident set (border drop +
    /// printable-area guide + snap points of the sheet) — camera-independent,
    /// epoch-keyed, so paper pan/zoom never re-tessellates the sheet.
    fn paper_sheet_wires_arc(&self) -> WireSet {
        // The cache is the screen's: a plot has colours of its own.
        let plotting = self.tessellation.plotting.get();
        if !plotting {
            let cache = self.caches.paper_sheet_cache.borrow();
            if let Some((epoch, gen, arc)) = cache.get(&self.session.current_layout) {
                if *epoch == self.epochs.geometry_epoch {
                    self.tessellation.last_model_wire_gen.set(*gen);
                    return arc.clone();
                }
            }
        }
        let layout_block = self.current_layout_block_handle();
        let scale = self.session.paper_annotation_scale_handle();
        let frozen = self.sheet_frozen_layers();
        let base =
            self.resident_wires_for(&self.view_spec(layout_block, None, scale, frozen.as_ref(), None));
        let mut wires = (*base.wires).clone();
        // The overall "sheet" viewport now IS the paper view itself, so its own
        // border rectangle must not be drawn as an entity on the sheet.
        let sheet = self.current_layout_sheet_viewport_handle();
        if sheet.is_valid() {
            let sheet_name = sheet.value().to_string();
            wires.retain(|w| w.name != sheet_name);
        }
        // Printable-area guide (paper inset by plot margins), paper space only.
        if let Some(pa) = self.printable_area_wire() {
            wires.push(pa);
        }
        // Last, so that an object's point on the edge of the sheet goes first.
        wires.extend(self.sheet_snap_wire());
        let arc = WireSet::new(Arc::new(wires), base.points);
        let gen = WIRE_CONTENT_GEN.fetch_add(1, Ordering::Relaxed);
        self.tessellation.last_model_wire_gen.set(gen);
        if plotting {
            return arc;
        }
        let mut cache = self.caches.paper_sheet_cache.borrow_mut();
        cache.retain(|_, (epoch, _, _)| *epoch == self.epochs.geometry_epoch);
        cache.insert(
            self.session.current_layout.clone(),
            (self.epochs.geometry_epoch, gen, arc.clone()),
        );
        arc
    }

    /// Build WireModels from all document entities for the current layout.
    /// Returns a shared `Arc` so `build_primitive()` can skip the clone during
    /// navigation frames where no preview wires are active.
    pub fn entity_wires_arc(&self) -> WireSet {
        let key = (self.epochs.geometry_epoch, self.epochs.camera_generation);
        {
            let cache = self.tessellation.wire_cache.borrow();
            if let Some((cached_key, gen, ref arc)) = *cache {
                if cached_key == key {
                    self.tessellation.last_model_wire_gen.set(gen);
                    return arc.clone();
                }
            }
        }
        let layout_block = self.current_layout_block_handle();
        // Model space: reuse the resident, camera-independent static wire set the
        // render already holds (keyed on geometry_epoch only). This is the FULL
        // entity set — pick / snap want every entity, not a view-culled subset —
        // and it does NOT re-tessellate on a camera move. The old path went
        // through the camera_generation-keyed, view-culled paper_sheet set, so
        // every pan/rotate cold-missed it and paid a full O(visible) re-tess
        // (~300 ms on large drawings) the first time hit-testing ran after the
        // move — the "jump" at the start of each gesture. The tile args are
        // unused by `model_tile_wires_arc`.
        if self.session.current_layout == "Model" {
            let cam = self.view_state.camera.borrow().clone();
            return self.model_tile_wires_arc(0, &cam, 1.0, 1.0);
        }
        // Paper space: extend sheet wires with projected viewport content.
        // This composite is the CPU pick/snap set; the projection follows the
        // paper camera, so the key keeps `camera_generation`.
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let sheet = self.paper_sheet_wires_arc();
        let mut wires = (*sheet.wires).clone();
        wires.extend(self.viewport_content_wires(layout_block, None, None, false, None));
        if started.is_some() {
            crate::perf_record!(
                "[perf] paper-entity-wires {:.1}ms wires={}",
                crate::perf::elapsed_ms(started),
                wires.len(),
            );
        }
        let arc = WireSet::new(Arc::new(wires), sheet.points);
        let gen = WIRE_CONTENT_GEN.fetch_add(1, Ordering::Relaxed);
        self.tessellation.last_model_wire_gen.set(gen);
        *self.tessellation.wire_cache.borrow_mut() = Some((key, gen, arc.clone()));
        arc
    }

    /// Build WireModels from all document entities + optional preview wire.
    ///
    /// Returns the memoized set by `Arc` — callers only ever iterate it, and
    /// the previous per-call deep clone was a full copy of every wire buffer
    /// (hundreds of MB on large mesh imports, #358).
    pub fn entity_wires(&self) -> Arc<Vec<WireModel>> {
        let wires = self.entity_wires_arc().all();
        match crate::scene::model::instance_model::expand_stubs(&wires) {
            std::borrow::Cow::Borrowed(_) => wires,
            std::borrow::Cow::Owned(expanded) => Arc::new(expanded),
        }
    }

    /// Return paper entities and projected model-viewport entities separately.
    /// A plot-only render override is applied to cloned wires; viewport entities
    /// and their saved display modes remain unchanged.
    pub fn plot_wire_groups(
        &self,
        render_mode_override: Option<document::entities::ViewportRenderMode>,
    ) -> (Vec<WireModel>, Vec<WireModel>) {
        self.plot_wire_groups_skipping(render_mode_override, &[])
    }

    /// The viewports of the current paper layout that plot shaded as they
    /// display, with their paper rectangle `[min_x, min_y, max_x, max_y]`. A
    /// plot draws these as a raster at the layout's shade-plot resolution, the
    /// way the reference application does, instead of as vector triangles.
    pub fn shaded_plot_viewports(
        &self,
        render_mode_override: Option<document::entities::ViewportRenderMode>,
    ) -> Vec<(Handle, [f64; 4])> {
        if self.session.current_layout == "Model" {
            return Vec::new();
        }
        let paper_block = self.current_layout_block_handle();
        let (_, _, viewport_handles) = self.paper_viewport_handles();
        let mut out = Vec::new();
        for handle in viewport_handles.iter().copied() {
            let Some(EntityType::Viewport(viewport)) = self.session.document.get_entity(handle) else {
                continue;
            };
            if viewport.common.owner_handle != paper_block || !viewport.is_on() {
                continue;
            }
            let mode = render_mode_override.unwrap_or(viewport_plot_mode(viewport));
            // The raster is the viewport as the screen draws it, so only a
            // viewport plotting in its own displayed mode can use it.
            let flags = view::render::render_mode_flags(mode);
            if mode != viewport.render_mode || !flags.mesh_fill || flags.hidden_line {
                continue;
            }
            let (half_w, half_h) = (viewport.width * 0.5, viewport.height * 0.5);
            if !(half_w > 0.0 && half_h > 0.0) {
                continue;
            }
            let (cx, cy) = (viewport.center.x, viewport.center.y);
            out.push((handle, [cx - half_w, cy - half_h, cx + half_w, cy + half_h]));
        }
        out
    }

    /// Whether a viewport's visual style draws the edges of its solids
    /// (the shaded-with-edges styles and the wireframes).
    pub fn viewport_shows_mesh_edges(&self, handle: Handle) -> bool {
        match self.session.document.get_entity(handle) {
            Some(EntityType::Viewport(viewport)) => {
                view::render::render_mode_flags(viewport.render_mode).show_3d_edges
            }
            _ => false,
        }
    }

    /// [`Self::plot_wire_groups`] without the model content of the viewports
    /// in `skip`, which a plot draws as rasters.
    pub fn plot_wire_groups_skipping(
        &self,
        render_mode_override: Option<document::entities::ViewportRenderMode>,
        skip: &[Handle],
    ) -> (Vec<WireModel>, Vec<WireModel>) {
        self.plot_wire_groups_seen(render_mode_override, skip, None)
    }

    /// [`Self::plot_wire_groups_skipping`], the Model tab laid flat as the camera `tab`
    /// shows it. Without one it stays in the drawing's coordinates, seen from above.
    pub fn plot_wire_groups_seen(
        &self,
        render_mode_override: Option<document::entities::ViewportRenderMode>,
        skip: &[Handle],
        tab: Option<&view::camera::Camera>,
    ) -> (Vec<WireModel>, Vec<WireModel>) {
        let _constraint_display = self.suppress_constraint_shading();
        let _plotting = self.plotting();
        let apply_mode = |wires: &mut Vec<WireModel>, mode| {
            let flags = view::render::render_mode_flags(mode);
            for wire in wires.iter_mut().filter(|wire| wire.fill_is_3d) {
                // In Hidden a face hides what is behind it and is empty itself.
                if (!flags.face3d_fill && !flags.mesh_fill) || flags.hidden_line {
                    wire.fill_tris.clear();
                    wire.fill_tris_low.clear();
                }
                if !flags.show_3d_edges {
                    wire.points.clear();
                    wire.points_low.clear();
                }
            }
        };
        if self.session.current_layout == "Model" {
            let mode = render_mode_override.unwrap_or_else(|| self.active_model_tile_render_mode());
            let mut wires = match tab {
                Some(camera) => self.tab_view_wires(camera, Some(mode)),
                // A plan, so solids show their top view.
                None => {
                    let wires = self.entity_wires_arc().all();
                    let mut wires =
                        crate::scene::model::instance_model::expand_stubs(&wires).into_owned();
                    let meshes = self.meshes_arc();
                    let above = [0.0, 0.0, 1.0];
                    let sight = plot_hiding::Sight::along(above);
                    let mut hiding = self.hiding_in(sight, &meshes, &wires, Some(mode));
                    let edges = self.mesh_wires_behind(
                        &meshes,
                        &mut wires,
                        sight,
                        None,
                        Some(mode),
                        hiding.as_ref(),
                    );
                    project::hollow_solids_seen_aslant(&mut wires, glam::Vec3::Z);
                    if let Some(hiding) = &mut hiding {
                        hiding.pattern_scale = self.model_pattern_scale();
                        // As a plot takes them; a part of an arc is no longer one.
                        wires.iter_mut().for_each(|wire| wire.resample_plot_curve(None));
                        hiding.cut_wires(&mut wires, &self.session.document);
                    }
                    wires.extend(edges);
                    wires
                }
            };
            apply_mode(&mut wires, mode);
            view::render::resolve_rules_for_bg(&mut wires, self.current_bg());
            // On screen the wire shader multiplies dash patterns by this ratio;
            // a plot has no shader, so apply it to the patterns themselves.
            if let Some(ratio) = view::render::model_linetype_ratio(&self.session.document) {
                for wire in wires.iter_mut().filter(|wire| wire.pattern_length() > 0.0) {
                    wire.scale_dash_pattern(ratio);
                }
            }
            return (wires, Vec::new());
        }
        let paper_block = self.current_layout_block_handle();
        let (_, _, viewport_handles) = self.paper_viewport_handles();
        let mut model_wires = Vec::new();
        for handle in viewport_handles.iter().copied() {
            let Some(EntityType::Viewport(viewport)) = self.session.document.get_entity(handle) else {
                continue;
            };
            if viewport.common.owner_handle != paper_block || !viewport.is_on() || skip.contains(&handle) {
                continue;
            }
            let mode = render_mode_override.unwrap_or(viewport_plot_mode(viewport));
            let mut wires =
                self.viewport_content_wires(paper_block, Some(handle), None, true, Some(mode));
            apply_mode(&mut wires, mode);
            model_wires.extend(wires);
        }
        let mut paper =
            crate::scene::model::instance_model::expand_stubs(&self.paper_sheet_wires_arc().all())
                .into_owned();
        // The sheet itself always displays and plots as a 2-D wireframe:
        // its 3-D faces are outlines, as on screen.
        apply_mode(&mut paper, document::entities::ViewportRenderMode::Wireframe2D);
        view::render::resolve_rules_for_bg(&mut paper, self.current_bg());
        (paper, model_wires)
    }

    /// Where each wire lies in the order of a plot. The edges of a solid or
    /// mesh take the place of their object, as in the 2-D wireframe. The faces
    /// a shaded view fills lie under all the rest, in the order they come in:
    /// what is behind them is out of the plot already. Not so behind a 3D face
    /// that is seen through, which has the place of its object.
    pub fn plot_wire_depths(&self, wires: &[WireModel]) -> Vec<f32> {
        let depths = self.draw_depth_map();
        let solids = self.solid_draw_order();
        let in_order = |wire: &WireModel| {
            Self::handle_from_wire_name(&wire.name)
                .is_some_and(|handle| depths.contains_key(&handle.value()))
        };
        wires
            .iter()
            .map(|wire| {
                let face = wire.fill_is_3d && !wire.fill_tris.is_empty();
                if face && wire.color[3] >= plot_hiding::OPAQUE {
                    return 0.0;
                }
                let by = if face || in_order(wire) { &depths } else { &solids };
                pipeline::wire_gpu::wire_draw_depth(wire, by.as_ref())
            })
            .collect()
    }

    /// Invalidate only the draw-order depth cache without dropping geometry tessellation.
    pub fn invalidate_draw_depth(&self) {
        *self.caches.draw_depth_cache.borrow_mut() = None;
    }

    /// Per-entity stable draw-order depth, keyed by entity handle value.
    /// A full build assigns sparse labels in effective draw order. Incremental
    /// Add/Remove then changes only the named handle: existing siblings retain
    /// their depth, avoiding an O(all entities) map rewrite and GPU const upload.
    /// See [`Self::draw_depth_generation`].
    pub(in crate::scene) fn draw_depth_generation(&self) -> u64 {
        self.epochs.draw_depth_generation.get()
    }

    /// [`Self::draw_depth_generation`] of the depths a sheet's own objects
    /// (`sheet`) or model content draws with.
    pub(in crate::scene) fn draw_depth_side_generation(&self, sheet: bool) -> u64 {
        self.epochs.draw_depth_side_generations.get()[usize::from(sheet)]
    }

    /// Which fingerprints a block's depths count in: model content, sheets.
    fn draw_depth_sides(block: Handle, model: Handle, sheets: &HashSet<Handle>) -> [bool; 2] {
        [!sheets.contains(&block), block != model]
    }

    fn draw_depth_sheet_blocks(&self) -> HashSet<Handle> {
        let model = self.model_space_block_handle();
        let mut sheets = self.session.layout_block_handles();
        sheets.remove(&model);
        sheets
    }

    #[doc(hidden)]
    pub fn draw_depth_map(&self) -> Arc<crate::scene::slot_table::DrawDepthMap> {
        self.update_draw_depth_map(false)
    }

    /// Only a REFEDIT checkout needs to fit the whole temporary batch at
    /// once. Ordinary edits keep their normal spacing and respread policy.
    fn update_draw_depth_map(&self, checkout: bool) -> Arc<crate::scene::slot_table::DrawDepthMap> {
        {
            let cache = self.caches.draw_depth_cache.borrow();
            if let Some(cache) = cache.as_ref() {
                if cache.epoch == self.epochs.geometry_epoch {
                    return Arc::clone(&cache.depths);
                }
            }
        }
        let perf = crate::perf::enabled();
        let t_depth = iced::time::Instant::now();

        // Replay Add/Remove into the retained sparse order directory. Removed
        // entries stay in `blocks`/`owners` as tombstones, so Undo/Redo restores
        // their exact prior label without shifting a sibling.
        let stale_cache = self.caches.draw_depth_cache.borrow_mut().take();
        let handed_out = stale_cache.is_some() || self.epochs.draw_depth_generation.get() != 0;
        let previous_depths = stale_cache
            .as_ref()
            .filter(|cache| cache.refedit_reload == Some(self.epochs.geometry_epoch))
            .map(|cache| (Arc::clone(&cache.depths), Arc::clone(&cache.solids)));
        let mut fallback = if stale_cache.is_some() { "journal" } else { "no-cache" };
        if let Some(mut cache) = stale_cache {
            if let Some(mut deltas) = self.replay_spatial_changes_since(cache.epoch) {
                // The replay hands its changes over in no order. Taken out of
                // order, a batch lands in the middle of itself: each addition
                // halves the room left there, and a few hundred used it up
                // and spread every depth again.
                deltas.sort_unstable_by_key(|(handle, _)| handle.value());
                if deltas
                    .iter()
                    .all(|(_, kind)| matches!(kind, ChangeKind::Modified))
                {
                    cache.epoch = self.epochs.geometry_epoch;
                    let arc = Arc::clone(&cache.depths);
                    *self.caches.draw_depth_cache.borrow_mut() = Some(cache);
                    return arc;
                }

                let mut depths = std::mem::take(&mut cache.depths);
                let map = Arc::make_mut(&mut depths);
                let mut solids_in_order = std::mem::take(&mut cache.solids);
                let solids = Arc::make_mut(&mut solids_in_order);
                let ms = self.model_space_block_handle();
                let mut incremental_ok = true;
                let mut prints = self.epochs.draw_depth_prints.get();
                let sheets = self.draw_depth_sheet_blocks();
                let account = |prints: &mut [u64; 2], block: Handle, delta: u64, add: bool| {
                    for (side, counts) in Self::draw_depth_sides(block, ms, &sheets).into_iter().enumerate() {
                        if counts {
                            prints[side] = if add {
                                prints[side].wrapping_add(delta)
                            } else {
                                prints[side].wrapping_sub(delta)
                            };
                        }
                    }
                };
                let set_depth = |depths: &mut crate::scene::slot_table::DrawDepthMap,
                                 prints: &mut [u64; 2],
                                 block: Handle,
                                 value: u64,
                                 depth: [f32; 2]| {
                    if let Some(old) = depths.insert(value, depth) {
                        account(prints, block, draw_depth_entry_print(value, old), false);
                    }
                    account(prints, block, draw_depth_entry_print(value, depth), true);
                };
                // What a block defined since holds, spread over the whole
                // range once it is all known: its references draw it within
                // the narrow band of their own depth, where the labels of a
                // block growing by the stride would round to one depth.
                let mut defined: HashMap<Handle, Vec<(u64, u64)>> = HashMap::default();
                let mut tables: HashMap<Handle, Option<&document::objects::SortEntitiesTable>> =
                    HashMap::default();
                for (index, &(handle, kind)) in deltas.iter().enumerate() {
                    match kind {
                        ChangeKind::Modified | ChangeKind::Record => {}
                        ChangeKind::Removed => {
                            solids.remove(&handle.value());
                            if let Some(old) = map.remove(&handle.value()) {
                                let block = draw_depth_owner(&cache, handle.value()).unwrap_or(ms);
                                account(&mut prints, block, draw_depth_entry_print(handle.value(), old), false);
                            }
                        }
                        ChangeKind::Added => {
                            let Some(entity) = self.session.document.get_entity(handle) else {
                                continue;
                            };
                            let solid = keeps_true_depth(entity);
                            let block_reference = matches!(entity, EntityType::Insert(_));
                            let common = entity.common();
                            let block = if common.owner_handle.is_null() {
                                ms
                            } else {
                                common.owner_handle
                            };
                            let value = handle.value();
                            if let Some(known_block) = draw_depth_owner(&cache, value) {
                                if known_block != block {
                                    fallback = "owner-moved";
                                    incremental_ok = false;
                                    break;
                                }
                                let restored = cache
                                    .blocks
                                    .get(&block)
                                    .and_then(|order| draw_depth_entry(order, &cache.keys, value));
                                let Some(entry) = restored else {
                                    fallback = "restore-missing";
                                    incremental_ok = false;
                                    break;
                                };
                                let depth = entry.depth();
                                if solid || block_reference {
                                    solids.insert(value, depth);
                                }
                                if !solid {
                                    set_depth(map, &mut prints, block, value, depth);
                                }
                                continue;
                            }
                            // The members of a block can come with an order
                            // of their own, as those of a dynamic block's
                            // representation do: its table decides (#5309).
                            let definition =
                                block != ms && block != cache.home && !sheets.contains(&block);
                            if definition
                                && tables
                                    .entry(block)
                                    .or_insert_with(|| sort_table(&self.session.document, block))
                                    .is_some_and(|table| table.contains(handle))
                            {
                                fallback = "sort-override";
                                incremental_ok = false;
                                break;
                            }
                            // Any other new handle has no SortEntitiesTable
                            // override; its effective key is its own handle.
                            if definition && !cache.blocks.contains_key(&block) {
                                defined.entry(block).or_default().push((value, value));
                                continue;
                            }
                            let order = cache.blocks.entry(block).or_default();
                            let position =
                                order.partition_point(|entry| entry.sort_key(&cache.keys) <= (value, value));
                            let remaining = if checkout { deltas.len() - index - 1 } else { 0 };
                            let Some((label, half_label)) =
                                inserted_draw_depth_label(order, position, remaining)
                            else {
                                // Pathological middle insertion exhausted the
                                // reserved label gap. A full rebuild is the safe
                                // rare fallback (ordinary monotonic adds use the
                                // two-million-slot tail reserve).
                                fallback = "label-gap";
                                incremental_ok = false;
                                break;
                            };
                            order.insert(
                                position,
                                DrawDepthEntry::new(value, label, half_label, false),
                            );
                            if block != cache.home {
                                cache.owners.insert(value, block);
                            }
                            let depth = draw_depth_value(label, half_label);
                            if solid || block_reference {
                                solids.insert(value, depth);
                            }
                            if !solid {
                                set_depth(map, &mut prints, block, value, depth);
                            }
                        }
                    }
                }
                if incremental_ok {
                    for (block, order) in defined {
                        let entries = seed_draw_depth_entries(order);
                        for entry in &entries {
                            cache.owners.insert(entry.handle, block);
                            set_depth(map, &mut prints, block, entry.handle, entry.depth());
                        }
                        cache.blocks.insert(block, entries);
                    }
                    self.epochs.draw_depth_prints.set(prints);
                    cache.depths = depths;
                    cache.solids = solids_in_order;
                    cache.epoch = self.epochs.geometry_epoch;
                    let arc = Arc::clone(&cache.depths);
                    *self.caches.draw_depth_cache.borrow_mut() = Some(cache);
                    if perf {
                        crate::perf_record!(
                            "[perf] draw-depth-patch {:>7.1}ms entries={} changes={}",
                            t_depth.elapsed().as_secs_f64() * 1000.0,
                            arc.len(),
                            deltas.len(),
                        );
                    }
                    return arc;
                }
            }
        }


        use document::objects::ObjectType;
        // Per-block SortEntitiesTable overrides: block -> (entity_val -> sort_val).
        let mut overrides: HashMap<Handle, HashMap<u64, u64>> = HashMap::default();
        for obj in self.session.document.objects.values() {
            if let ObjectType::SortEntitiesTable(t) = obj {
                if !t.is_empty() {
                    overrides.insert(
                        t.block_owner_handle,
                        t.entries()
                            .map(|e| (e.entity_handle.value(), e.sort_handle.value()))
                            .collect(),
                    );
                }
            }
        }
        let ms = self.model_space_block_handle();
        // Group entities by owning block, carrying each entity's effective key.
        let mut by_block: HashMap<Handle, Vec<(u64, u64)>> = HashMap::default();
        // 3D meshes keep real geometric depth — their place in the order goes
        // in a map of its own, so 3D occlusion is never flattened.
        let mut true_depth: HashSet<u64> = HashSet::default();
        let mut block_references: HashSet<u64> = HashSet::default();
        for e in self.session.document.entities() {
            let c = e.common();
            if keeps_true_depth(e) {
                true_depth.insert(c.handle.value());
            } else if matches!(e, EntityType::Insert(_)) {
                block_references.insert(c.handle.value());
            }
            let block = if c.owner_handle.is_null() {
                ms
            } else {
                c.owner_handle
            };
            let hv = c.handle.value();
            let eff = overrides
                .get(&block)
                .and_then(|m| m.get(&hv))
                .copied()
                .unwrap_or(hv);
            by_block.entry(block).or_default().push((hv, eff));
        }
        let total_entries: usize = by_block.values().map(Vec::len).sum();
        let mut depth_map: crate::scene::slot_table::DrawDepthMap =
            slot_table::DrawDepthMap::with_capacity(total_entries);
        let mut solids = slot_table::DrawDepthMap::new();
        let mut owners = slot_table::DrawDepthOwners::new();
        let mut keys = slot_table::DrawDepthKeys::new();
        let mut blocks: HashMap<Handle, Vec<DrawDepthEntry>> =
            HashMap::with_capacity_and_hasher(by_block.len(), Default::default());
        let home = draw_depth_home(&by_block, ms);
        for (block, mut order) in by_block {
            order.sort_unstable_by_key(|(handle, effective)| (*effective, *handle));
            for &(handle, effective) in order.iter().filter(|(handle, effective)| handle != effective) {
                keys.insert(handle, effective);
            }
            let entries = seed_draw_depth_entries(order);
            for entry in &entries {
                let depth = entry.depth();
                let solid = true_depth.contains(&entry.handle);
                if solid || block_references.contains(&entry.handle) {
                    solids.insert(entry.handle, depth);
                }
                if !solid {
                    depth_map.insert(entry.handle, depth);
                }
                if block != home {
                    owners.insert(entry.handle, block);
                }
            }
            blocks.insert(block, entries);
        }
        // The labels were assigned afresh, so an existing entity's depth can
        // have moved: anything holding a baked depth rebuilds, unless every
        // depth came out as it was (the same order labels the same).
        let sheets = self.draw_depth_sheet_blocks();
        let mut prints = [0u64; 2];
        for (&block, entries) in &blocks {
            let sides = Self::draw_depth_sides(block, ms, &sheets);
            for entry in entries {
                let Some(&depth) = depth_map.get(&entry.handle) else {
                    continue;
                };
                let print = draw_depth_entry_print(entry.handle, depth);
                for (side, counts) in sides.into_iter().enumerate() {
                    if counts {
                        prints[side] = prints[side].wrapping_add(print);
                    }
                }
            }
        }
        let first = self.epochs.draw_depth_generation.get() == 0;
        let held = self.epochs.draw_depth_prints.get();
        // A reloaded xref gets fresh handles and may bring its own SORTENTS
        // table. Recompute the exact order, but keep the depth generation if
        // no surviving entity moved. Changed definitions and placements have
        // already been evicted by the REFEDIT reference scan.
        let unchanged = previous_depths.is_some_and(|(old, old_solids)| {
            depth_map.iter().all(|(h, d)| old.get(&h).is_none_or(|prior| prior == d))
                && solids.iter().all(|(h, d)| old_solids.get(&h).is_none_or(|prior| prior == d))
        });
        if first || (prints != held && !unchanged) {
            let next = self.epochs.draw_depth_generation.get().wrapping_add(1);
            self.epochs.draw_depth_generation.set(next);
            if handed_out {
                self.epochs.draw_depths_moved_epoch.set(self.epochs.geometry_epoch);
            }
            let mut sides = self.epochs.draw_depth_side_generations.get();
            for side in 0..2 {
                if first || prints[side] != held[side] {
                    sides[side] = next;
                }
            }
            self.epochs.draw_depth_side_generations.set(sides);
        }
        self.epochs.draw_depth_prints.set(prints);
        let arc = Arc::new(depth_map);
        *self.caches.draw_depth_cache.borrow_mut() = Some(DrawDepthCache {
            epoch: self.epochs.geometry_epoch,
            refedit_reload: None,
            depths: Arc::clone(&arc),
            solids: Arc::new(solids),
            blocks,
            owners,
            keys,
            home,
        });
        if perf {
            crate::perf_record!(
                "[perf] draw-depth     {:>7.1}ms entries={} reason={fallback}",
                t_depth.elapsed().as_secs_f64() * 1000.0,
                arc.len(),
            );
        }
        arc
    }

    /// Where the meshes, the solids and the block references lie in the same
    /// order as [`Self::draw_depth_map`].
    pub(in crate::scene) fn solid_draw_order(&self) -> Arc<slot_table::DrawDepthMap> {
        self.draw_depth_map();
        let cache = self.caches.draw_depth_cache.borrow();
        cache.as_ref().map(|cache| Arc::clone(&cache.solids)).unwrap_or_default()
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub fn hatch_models_arc(&self) -> Arc<Vec<HatchModel>> {
        self.hatch_models_arc_for_view(true)
    }

    /// Whether `handle` is an INSERT that can place a hatch fill, because a
    /// block it references, directly or nested, holds one. An INSERT of plain
    /// geometry can move without touching any hatch cache. `memo` is the
    /// per-block answer shared across the handles of one validity check.
    fn insert_may_place_hatches(
        &self,
        handle: Handle,
        memo: &RefCell<std::collections::HashMap<String, bool>>,
    ) -> bool {
        let Some(entity @ EntityType::Insert(_)) = self.session.document.get_entity(handle) else {
            return false;
        };
        render_graph::entity_render_block_uses(&self.session.document, entity, self.display_settings.annotation_scale)
            .into_iter()
            .filter(|block_use| block_use.active)
            .any(|block_use| {
                render_graph::block_contains_hatch(
                    &self.session.document,
                    &block_use.insert.block_name,
                    &mut memo.borrow_mut(),
                )
            })
    }

    /// Bring a stale resident hatch list up to date by redoing only the
    /// INSERTs that changed since it was built. `None` whenever that is not
    /// provably equivalent to a full rebuild (no replayable journal, a direct
    /// fill or an unknown reference changed), and the caller rebuilds.
    fn patch_hatch_models(
        &self,
        key: &(Handle, String),
        target_block: Handle,
        scale: Option<Handle>,
        sel_sig: u64,
    ) -> Option<Arc<Vec<HatchModel>>> {
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let (epoch, cached) = {
            let cache = self.caches.hatch_cache.borrow();
            let (epoch, cached_sel, arc) = cache.get(key)?;
            if *cached_sel != sel_sig {
                return None;
            }
            (*epoch, Arc::clone(arc))
        };
        if !self.draw_depths_kept_since(epoch) {
            return None;
        }
        let hosts = {
            let held = self.memos.hatch_hosts.borrow();
            let (weak, hosts) = held.get(key)?;
            if !weak
                .upgrade()
                .is_some_and(|live| Arc::ptr_eq(&live, &cached))
                || hosts.len() != cached.len()
            {
                return None;
            }
            Arc::clone(hosts)
        };
        let changes = self.replay_since(epoch)?;
        let known_hosts: rustc_hash::FxHashSet<Handle> = hosts
            .iter()
            .copied()
            .filter(|host| !host.is_null())
            .collect();
        let memo = RefCell::new(std::collections::HashMap::new());
        let mut redo: rustc_hash::FxHashSet<Handle> = rustc_hash::FxHashSet::default();
        let mut rebuilt_inserts: rustc_hash::FxHashSet<Handle> = rustc_hash::FxHashSet::default();
        let mut rebuilt_direct = Vec::new();
        for (handle, _) in &changes {
            if self.models.hatches.contains_key(handle) {
                // Direct hatches can be updated by handle. A hatch inside a
                // block can affect many placements and still needs the full
                // path.
                let entity = self.session.document.get_entity(*handle)?;
                if !self.belongs_to_visible_block(
                    *handle,
                    entity.common().owner_handle,
                    target_block,
                ) {
                    return None;
                }
                redo.insert(*handle);
                rebuilt_direct.push(*handle);
                continue;
            }
            match self.session.document.get_entity(*handle) {
                // Gone: harmless when it drew fills as a reference, unknown
                // otherwise (it may have been a direct fill).
                None => {
                    if !known_hosts.contains(handle) {
                        return None;
                    }
                    redo.insert(*handle);
                }
                Some(EntityType::Insert(_)) => {
                    redo.insert(*handle);
                    rebuilt_inserts.insert(*handle);
                }
                // Another kind of reference (a dimension's arrowhead block,
                // say) is not rebuilt per host here.
                Some(entity) => {
                    if known_hosts.contains(handle)
                        || render_graph::entity_render_block_uses(
                            &self.session.document,
                            entity,
                            self.display_settings.annotation_scale,
                        )
                        .into_iter()
                        .filter(|block_use| block_use.active)
                        .any(|block_use| {
                            render_graph::block_contains_hatch(
                                &self.session.document,
                                &block_use.insert.block_name,
                                &mut memo.borrow_mut(),
                            )
                        })
                    {
                        return None;
                    }
                }
            }
        }
        let fresh = if rebuilt_inserts.is_empty() {
            Vec::new()
        } else {
            self.hatch_models_for_hosts(
                target_block,
                &rebuilt_inserts,
                scale,
                self.annotation_all_visible(),
            )
        };
        let mut models = Vec::with_capacity(cached.len());
        let mut new_hosts = Vec::with_capacity(cached.len());
        for (model, host) in cached.iter().zip(hosts.iter()) {
            if redo.contains(host) {
                continue;
            }
            models.push(model.clone());
            new_hosts.push(*host);
        }
        if !rebuilt_direct.is_empty() {
            let all_visible = self.annotation_all_visible();
            let bg = self.current_bg();
            let depths = self.draw_depth_map();
            for handle in rebuilt_direct {
                if !self.hatch_fill_shown(handle, target_block, None, scale, all_visible) {
                    continue;
                }
                let (backdrop, fill) = self.synced_hatch_model(
                    handle,
                    &self.models.hatches[&handle],
                    scale,
                    None,
                    bg,
                    &depths,
                    false,
                );
                for model in backdrop.into_iter().chain(std::iter::once(fill)) {
                    models.push(model);
                    new_hosts.push(handle);
                }
            }
        }
        let fresh_count = fresh.len();
        for (host, model) in fresh {
            new_hosts.push(host);
            models.push(model);
        }
        let arc = Arc::new(models);
        self.caches.hatch_cache.borrow_mut().insert(
            key.clone(),
            (self.epochs.geometry_epoch, sel_sig, Arc::clone(&arc)),
        );
        self.memos.hatch_hosts
            .borrow_mut()
            .insert(key.clone(), (Arc::downgrade(&arc), Arc::new(new_hosts)));
        if let Some(started) = started {
            crate::perf_record!(
                "[perf] hatch-models patch={:.1}ms hosts={} fresh={} models={}",
                started.elapsed().as_secs_f64() * 1000.0,
                redo.len(),
                fresh_count,
                arc.len(),
            );
        }
        Some(arc)
    }

    fn hatch_models_arc_for_view(&self, requested_tint_selected: bool) -> Arc<Vec<HatchModel>> {
        if self.constraint_shading_active() {
            let _ = self.block_constraint_report(self.block_edit.block_edit_block.unwrap());
        }
        // Model-space selection is rendered as a tiny overlay. Keep the
        // resident model set stable across select/deselect so its expensive
        // tessellation/style sync and GPU buffers remain warm.
        let tint_selected = requested_tint_selected && self.session.current_layout != "Model";
        // Hatch models bake the selection tint (issue #71), so they depend on
        // the selected set in paper layouts, but NOT on hover. Keying on
        // `selection_generation` (which also bumps on every hover) made each
        // hover-over a new entity rebuild every hatch model.
        let sel_sig = if tint_selected {
            self.selected_hatch_sig()
        } else {
            0
        };
        let target_block = self.content_render_block_handle();
        let hatch_memo = RefCell::new(std::collections::HashMap::new());
        let key = (
            target_block,
            if self.constraint_shading_active() {
                format!("{}:constraint-status", self.session.current_layout)
            } else {
                self.session.current_layout.clone()
            },
        );
        {
            let reuse = {
                let cache = self.caches.hatch_cache.borrow();
                match cache.get(&key) {
                    // Selection tint is baked in, so the selected set must also
                    // match; category = a changed direct fill or an INSERT
                    // whose expanded block tree can contain hatch fills.
                    Some((cached_epoch, cached_sel, arc))
                        if *cached_sel == sel_sig
                            && self.category_cache_valid(
                                *cached_epoch,
                                CACHE_CATEGORY_HATCH | CACHE_CATEGORY_INSERT_HATCH,
                                |h| {
                                    self.models.hatches.contains_key(&h)
                                        || self.insert_may_place_hatches(h, &hatch_memo)
                                        // An INSERT that drew fills before
                                        // the edit (repointed to a plain
                                        // block) still changes the list.
                                        || self.memos.hatch_hosts.borrow().get(&key).is_some_and(
                                            |(_, hosts)| hosts.contains(&h),
                                        )
                                },
                            ) =>
                    {
                        Some(Arc::clone(arc))
                    }
                    _ => None,
                }
            };
            if let Some(arc) = reuse {
                if let Some((e, _, _)) = self.caches.hatch_cache.borrow_mut().get_mut(&key) {
                    *e = self.epochs.geometry_epoch;
                }
                return arc;
            }
        }
        let scale = if self.session.current_layout == "Model" {
            self.displayed_annotation_scale_handle()
        } else {
            self.session.paper_annotation_scale_handle()
        };
        // Out of date, but when the journal reaches back to the cached list
        // and only some INSERTs changed, redo just those references' fills.
        if !tint_selected && !self.constraint_shading_active() {
            if let Some(arc) = self.patch_hatch_models(&key, target_block, scale, sel_sig) {
                return arc;
            }
        }
        let build_started = crate::perf::enabled().then(iced::time::Instant::now);
        let (models, hosts) =
            self.synced_hatch_models_hosted(&self.view_spec(target_block, None, scale, None, None), tint_selected);
        let arc = Arc::new(models);
        self.memos.hatch_hosts
            .borrow_mut()
            .insert(key.clone(), (Arc::downgrade(&arc), Arc::new(hosts)));
        let build_ms = crate::perf::elapsed_ms(build_started);
        if build_ms >= 1.0 {
            crate::perf_record!(
                "[perf] hatch-models rebuild={build_ms:.1}ms models={} source_hatches={} selected={} tint_selected={tint_selected}",
                arc.len(),
                self.models.hatches.len(),
                self.session.selection_set.selected.len(),
            );
        }
        self.caches.hatch_cache
            .borrow_mut()
            .insert(key, (self.epochs.geometry_epoch, sel_sig, Arc::clone(&arc)));
        arc
    }

    /// Order-independent signature of the selected set. Cheap (the set is
    /// normally a handful of entities) and unchanged by hover, so caches that
    /// only depend on what's *selected* don't thrash on rollover.
    fn selected_set_sig(&self) -> u64 {
        let mut sig: u64 = self.session.selection_set.selected.len() as u64;
        for h in self.session.selection_set.selected.iter() {
            sig ^= h.value().wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
        sig
    }

    fn selected_hatch_sig(&self) -> u64 {
        self.selection_summary().0
    }

    /// Whether a table is among the selected entities.
    pub(super) fn table_selected(&self) -> bool {
        self.selection_summary().1
    }

    fn selection_summary(&self) -> (u64, bool) {
        let set = &self.session.selection_set;
        let key = (
            set.selection_generation,
            self.epochs.geometry_epoch,
            set.selected.len(),
            self.models.hatches.len(),
        );
        if let Some((cached, summary)) = self.caches.selection_summary.get() {
            if cached == key {
                return summary;
            }
        }
        let mut sig = 0u64;
        let mut count = 0u64;
        let mut table = false;
        for &h in &set.selected {
            let entity = self.session.document.get_entity(h);
            table |= matches!(entity, Some(EntityType::Table(_)));
            if !self.models.hatches.contains_key(&h) && !matches!(entity, Some(EntityType::Insert(_))) {
                continue;
            }
            count += 1;
            sig ^= h.value().wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
        let summary = (sig ^ count, table);
        self.caches.selection_summary.set(Some((key, summary)));
        summary
    }

    /// Whether a wipeout-model set cached at `cached_epoch` is still current.
    ///
    /// The displayed set also contains masks expanded from INSERTs. COPY and
    /// grip edits modify or add INSERT handles without changing the child
    /// WIPEOUT entity, so both categories count, removed INSERTs included via
    /// the recorded removal bits. Moving plain geometry touches neither and
    /// leaves the set exactly as it was.
    ///
    /// Both cache paths ask through here, because they did not: the
    /// per-viewport one compared `geometry_epoch` outright, so a drag of plain
    /// geometry in a paper-space viewport rebuilt every mask in the drawing —
    /// 96 ms a frame, 153 frames of one measured drag, 14.8 s in all — while
    /// the same drag in model space kept them. Sharing the predicate is what
    /// stops the two drifting apart again.
    fn wipeout_cache_current(&self, cached_epoch: u64, cached_empty: bool) -> bool {
        let any_wipeout = std::cell::OnceCell::<bool>::new();
        let mut block_wipeouts = std::collections::HashMap::new();
        let attached = &self.session.visibility.attached_graphics;
        let dependencies = self.caches.dependency_index_cache.borrow();
        let mask_hosts = dependencies
            .as_ref()
            .filter(|_| cached_empty && self.block_edit.block_edit_block.is_none())
            .map(|index| &index.wipeout_hosts);
        self.category_cache_valid_with_kind(
            cached_epoch,
            CACHE_CATEGORY_WIPEOUT | CACHE_CATEGORY_INSERT_HATCH,
            |h, kind| {
                if attached.masks_with(h) {
                    return true;
                }
                // An INSERT only matters when a block it places holds a mask;
                // moving plain geometry leaves the set as it was.
                match self.session.document.get_entity(h) {
                    Some(EntityType::Wipeout(_)) => true,
                    // An addition has no old placement to invalidate. Reuse
                    // the mask cache when the new reference contains none.
                    Some(EntityType::Insert(reference)) if kind == ChangeKind::Added => {
                        render_graph::block_contains_wipeout(
                            &self.session.document,
                            &reference.block_name,
                            &mut block_wipeouts,
                        )
                    }
                    // An empty cache has no old placements to remove. If the
                    // live graph also has no path from this entity to a mask,
                    // this edit cannot add one to the cached view.
                    Some(_) if mask_hosts.is_some() => {
                        mask_hosts.is_some_and(|hosts| hosts.contains(&h))
                    }
                    // Without a single mask in the drawing no INSERT can place
                    // one; skip walking the block tree of every edited INSERT.
                    Some(EntityType::Insert(_))
                        if !*any_wipeout.get_or_init(|| {
                            self.session.document
                                .entities()
                                .any(|e| matches!(e, EntityType::Wipeout(_)))
                        }) =>
                    {
                        false
                    }
                    // No host list is kept: the INSERT may have placed a mask
                    // before the edit (its block repointed), so any INSERT
                    // edit counts.
                    Some(EntityType::Insert(_)) => true,
                    _ => false,
                }
            },
        )
    }

    pub fn wipeout_models_arc(&self) -> Arc<Vec<HatchModel>> {
        let target_block = self.content_render_block_handle();
        let scale = if self.session.current_layout == "Model" {
            self.displayed_annotation_scale_handle()
        } else {
            self.session.paper_annotation_scale_handle()
        };
        let key = (target_block, self.session.current_layout.clone(), self.paper_mask_sig(target_block, scale));
        {
            let reuse = {
                let cache = self.caches.wipeout_cache.borrow();
                match cache.get(&key) {
                    Some((cached_epoch, arc))
                        if self.wipeout_cache_current(*cached_epoch, arc.is_empty()) =>
                    {
                        Some(Arc::clone(arc))
                    }
                    _ => None,
                }
            };
            if let Some(arc) = reuse {
                if let Some((e, _)) = self.caches.wipeout_cache.borrow_mut().get_mut(&key) {
                    *e = self.epochs.geometry_epoch;
                }
                return arc;
            }
        }
        let rebuild_started = crate::perf::enabled().then(iced::time::Instant::now);
        let arc = Arc::new(self.wipeout_models(
            target_block,
            None,
            scale,
            self.annotation_all_visible(),
            None,
        ));
        if let Some(started) = rebuild_started {
            crate::perf_record!(
                "[perf] wipeout-models rebuild={:.1}ms models={}",
                started.elapsed().as_secs_f64() * 1000.0,
                arc.len(),
            );
        }
        self.caches.wipeout_cache
            .borrow_mut()
            .insert(key, (self.epochs.geometry_epoch, Arc::clone(&arc)));
        arc
    }

    pub fn images_arc(&self) -> Arc<Vec<ImageModel>> {
        let images = self.base_images_arc();
        #[cfg(not(target_arch = "wasm32"))]
        if self.session.current_layout == "Model" {
            return self.viewport_display(Handle::NULL, images);
        }
        images
    }

    fn base_images_arc(&self) -> Arc<Vec<ImageModel>> {
        let target_block = self.content_render_block_handle();
        {
            let reuse = {
                let cache = self.caches.image_cache.borrow();
                match cache.get(&target_block) {
                    Some((cached_epoch, arc))
                        if self.category_cache_valid(
                            *cached_epoch,
                            CACHE_CATEGORY_IMAGE,
                            |h| self.affects_image_cache(h),
                        ) =>
                    {
                        Some(Arc::clone(arc))
                    }
                    _ => None,
                }
            };
            if let Some(arc) = reuse {
                // No image changed since — keep it warm, just advance the sync
                // epoch so the next replay window stays short.
                if let Some((e, _)) = self.caches.image_cache.borrow_mut().get_mut(&target_block) {
                    *e = self.epochs.geometry_epoch;
                }
                return arc;
            }
        }
        let scale = if self.session.current_layout == "Model" {
            self.displayed_annotation_scale_handle()
        } else {
            self.session.paper_annotation_scale_handle()
        };
        let arc = Arc::new(self.image_models(
            target_block,
            None,
            scale,
            self.annotation_all_visible(),
            None,
        ));
        self.caches.image_cache
            .borrow_mut()
            .insert(target_block, (self.epochs.geometry_epoch, Arc::clone(&arc)));
        arc
    }

    /// Splice a re-delivered raster's fresh model into every cached gathered
    /// image list. The reseed takes no geometry bump — the entity, its draw
    /// order and every wire are untouched — so the lists stay valid and only
    /// their rasters are refreshed; without this the gather would re-walk the
    /// whole drawing on the UI thread right after the view settled (#3339).
    /// A raster replacement changes pixels, size and the triangles the
    /// raster is drawn with (one with a zoomed-in region has the whole
    /// picture and the region in one texture) — the gathered placement, clip
    /// and draw depth stay valid — so lists that are current are patched in
    /// place, an instanced clone (an image inside a block reference) through
    /// the placement its corners give; lists already stale for other
    /// reasons are evicted so the next gather rebuilds them. The sheet of a
    /// layout keeps a list of its own pictures, patched the same way.
    pub fn patch_image_caches(&self, prev_epoch: u64, handles: &[Handle]) {
        self.patch_image_lists(prev_epoch, handles, |_, _| {});
    }

    fn patch_image_lists(
        &self,
        prev_epoch: u64,
        handles: &[Handle],
        mut on_patch: impl FnMut(*const Vec<ImageModel>, &Arc<Vec<ImageModel>>),
    ) {
        if handles.is_empty() {
            return;
        }
        let perf = crate::perf::enabled();
        let started = perf.then(iced::time::Instant::now);
        let a = self.patch_image_cache_entries(
            &self.caches.image_cache, prev_epoch, handles, &mut on_patch,
        );
        let b = self.patch_image_cache_entries(
            &self.caches.frozen_image_cache, prev_epoch, handles, &mut on_patch,
        );
        let c = self.patch_paper_sheet_images(prev_epoch, handles);
        let counts = (a.0 + b.0 + c.0, a.1 + b.1 + c.1, a.2 + b.2 + c.2);
        if perf {
            crate::perf_record!(
                "[perf] image-patch   {:>7.2}ms entries={} lists_patched={} evicted={}",
                started.map_or(0.0, |s| s.elapsed().as_secs_f64() * 1000.0),
                counts.0,
                counts.1,
                counts.2,
            );
        }
    }

    /// Returns (entries seen, lists patched, lists evicted for a rebuild).
    fn patch_image_cache_entries<K>(
        &self,
        cache: &RefCell<HashMap<K, (u64, Arc<Vec<ImageModel>>)>>,
        prev_epoch: u64,
        handles: &[Handle],
        on_patch: &mut impl FnMut(*const Vec<ImageModel>, &Arc<Vec<ImageModel>>),
    ) -> (usize, usize, usize) {
        let epoch = self.epochs.geometry_epoch;
        let mut seen = 0usize;
        let mut patched = 0usize;
        let mut stale = 0usize;
        cache.borrow_mut().retain(|_, (entry_epoch, arc)| {
            seen += 1;
            // A list the patch cannot reason about — one that predates other
            // changes, or holds an instanced clone whose placement its
            // corners do not give — is evicted: the reseed records no geometry change, so the
            // journal replay would otherwise revalidate it with the old pixels.
            if *entry_epoch != prev_epoch || self.holds_unplaceable_clone(arc, handles) {
                stale += 1;
                return false;
            }
            let previous = Arc::as_ptr(arc);
            if self.splice_fresh_images(arc, handles) {
                on_patch(previous, arc);
                *entry_epoch = epoch;
                patched += 1;
            }
            true
        });
        (seen, patched, stale)
    }

    /// The same for the list the sheet of each layout keeps of its own
    /// pictures (`paper_sheet_render_models_for_view`). A sheet whose list
    /// holds none of `handles` is left as it is, whatever its epoch: the
    /// reseed has nothing for it.
    fn patch_paper_sheet_images(
        &self,
        prev_epoch: u64,
        handles: &[Handle],
    ) -> (usize, usize, usize) {
        let epoch = self.epochs.geometry_epoch;
        let mut seen = 0usize;
        let mut patched = 0usize;
        let mut stale = 0usize;
        self.caches.paper_sheet_render_cache
            .borrow_mut()
            .retain(|_, sheet| {
                seen += 1;
                let holds = sheet
                    .images
                    .iter()
                    .any(|model| model.entity.is_some_and(|entity| handles.contains(&entity)));
                if !holds {
                    return true;
                }
                if sheet.epoch != prev_epoch || self.holds_unplaceable_clone(&sheet.images, handles) {
                    stale += 1;
                    return false;
                }
                if self.splice_fresh_images(&mut sheet.images, handles) {
                    sheet.epoch = epoch;
                    patched += 1;
                }
                true
            });
        (seen, patched, stale)
    }

    /// `list` holds one of `handles` as an instanced clone (an image inside
    /// a block reference) whose placement cannot be read back from its
    /// corners (a degenerate quad), so only the gather can place it.
    fn holds_unplaceable_clone(&self, list: &[ImageModel], handles: &[Handle]) -> bool {
        list.iter().any(|model| {
            model.render_instance.is_some()
                && model.entity.is_some_and(|entity| handles.contains(&entity))
                && model.entity.and_then(|entity| self.models.images.get(&entity)).is_some_and(
                    |fresh| image_clone_placement(fresh, model).is_none(),
                )
        })
    }

    /// Gives the entries of `list` that serve `handles` the rasters the scene
    /// has for them now, and drops those whose raster did not come back.
    /// Returns whether the list held any.
    fn splice_fresh_images(&self, list: &mut Arc<Vec<ImageModel>>, handles: &[Handle]) -> bool {
        // Even a no-op make_mut would break a viewport's weak source link.
        if !list.iter().any(|m| m.entity.is_some_and(|h| handles.contains(&h))) {
            return false;
        }
        Arc::make_mut(list).retain_mut(|model| {
            let Some(entity) = model.entity else {
                return true;
            };
            if !handles.contains(&entity) {
                return true;
            }
            match self.models.images.get(&entity) {
                Some(fresh) => {
                    model.file_path = fresh.file_path.clone();
                    model.pixels = Arc::clone(&fresh.pixels);
                    model.width = fresh.width;
                    model.height = fresh.height;
                    model.atlas = fresh.atlas;
                    // The triangles go with the texture: they say
                    // which part of it each one draws. A clone's are
                    // placed as the gather placed its corners.
                    let place = model
                        .render_instance
                        .is_some()
                        .then(|| image_clone_placement(fresh, model))
                        .flatten();
                    model.verts.clone_from(&fresh.verts);
                    if let Some(place) = place {
                        for vertex in &mut model.verts {
                            let point = place(split_sum(vertex.pos, vertex.pos_low));
                            (vertex.pos, vertex.pos_low) = split_f64(point);
                        }
                    }
                    true
                }
                None => {
                    // The raster did not come back; the cached list drops
                    // the entry the rebuild would not gather either.
                    false
                }
            }
        });
        true
    }

    /// Image / OLE-frame models owned by `target_block`, optionally dropping
    /// those whose layer is frozen in a content viewport (`frozen`).
    fn image_models(
        &self,
        target_block: Handle,
        frozen: Option<&HashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        viewport: Option<Handle>,
    ) -> Vec<ImageModel> {
        self.collect_images(
            target_block,
            frozen,
            annotation_scale_handle,
            all_visible,
            viewport,
            false,
            |mut image, context, _| {
                image.cuts = image.cuts_among(&context.clips);
                image.turned_cuts = image.turned_cuts_among(&context.turned_clips);
                Some(image)
            },
        )
    }

    pub fn paper_plot_images(&self) -> Vec<crate::scene::project::PlotImage> {
        let scale = if self.session.current_layout == "Model" {
            self.displayed_annotation_scale_handle()
        } else {
            self.session.paper_annotation_scale_handle()
        };
        let frozen = self.sheet_frozen_layers();
        self.placed_images(
            self.current_layout_block_handle(),
            frozen.as_ref(),
            scale,
            self.annotation_all_visible(),
            None,
            true,
        )
    }

    fn placed_images(
        &self,
        target_block: Handle,
        frozen: Option<&HashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        viewport: Option<Handle>,
        plotting: bool,
    ) -> Vec<crate::scene::project::PlotImage> {
        self.collect_images(
            target_block,
            frozen,
            annotation_scale_handle,
            all_visible,
            viewport,
            plotting,
            |mut image, context, entity| {
                let turned = image.turned_cuts_among(&context.turned_clips);
                turned.iter().all(|clip| image.cut_by_clip(clip)).then(|| crate::scene::project::PlotImage {
                    clips: image.cuts_among(&context.clips),
                    image,
                    raster_fade: match entity {
                        EntityType::RasterImage(raster) => raster.fade.min(100),
                        // The pictures of a DWF sheet keep their own pixels.
                        EntityType::Underlay(underlay)
                            if crate::entities::underlay::definition(underlay, &self.session.document)
                                .is_some_and(|def| def.underlay_type == document::entities::UnderlayType::Pdf) =>
                        {
                            underlay.fade.min(100)
                        }
                        _ => 0,
                    },
                    region_adjustments: match entity {
                        EntityType::RasterImage(raster) if self.is_region_image(raster) => {
                            Some([raster.brightness, raster.contrast])
                        }
                        _ => None,
                    },
                    underlay_page: plotting.then(|| self.underlay_page(entity)).flatten(),
                })
            },
        )
    }

    /// The page a PDF underlay shows in its own colours; `None` for one drawn
    /// with its contrast lowered or in monochrome, and for anything else.
    fn underlay_page(&self, entity: &EntityType) -> Option<crate::scene::project::UnderlayPage> {
        use document::entities::{UnderlayDisplayFlags, UnderlayType};
        let EntityType::Underlay(underlay) = entity else {
            return None;
        };
        let def = crate::entities::underlay::definition(underlay, &self.session.document)?;
        if def.underlay_type != UnderlayType::Pdf
            || underlay.contrast < 100
            || underlay.flags.contains(UnderlayDisplayFlags::MONOCHROME)
        {
            return None;
        }
        // The same reading of the page as the raster's.
        let page = crate::entities::underlay::page_of(def).trim().parse::<usize>();
        Some(crate::scene::project::UnderlayPage {
            source: model::pdf_layers::underlay_source(underlay, &def.file_path),
            page: page.unwrap_or(1).max(1) - 1,
            white_clear: underlay
                .flags
                .contains(UnderlayDisplayFlags::ADJUST_FOR_BACKGROUND),
        })
    }

    /// Whether OLEHIDE leaves `entity` out of the views.
    pub fn ole_hidden(&self, entity: &EntityType) -> bool {
        matches!(entity, EntityType::Ole2Frame(ole)
            if crate::entities::ole2frame::hidden(ole, self.display_settings.display_options.ole_hide))
    }

    /// The root entities of `block` that may hold or place a picture or a
    /// fill: all but the plain line, curve, point and text primitives, which
    /// own no content. Found once per geometry epoch and shared by every
    /// view and sheet: the image and fill walks then skip the millions of
    /// lines and labels of a large drawing.
    pub(super) fn content_walk_targets(&self, block: Handle) -> Arc<rustc_hash::FxHashSet<Handle>> {
        let epoch = self.epochs.geometry_epoch;
        let Some(record) = self
            .session
            .document
            .block_records
            .iter()
            .find(|record| record.handle == block)
        else {
            return Arc::default();
        };
        let count = record.entity_handles.len();
        if let Some((at, len, targets)) = self.caches.content_walk_targets.borrow().get(&block) {
            if *at == epoch && *len == count {
                return Arc::clone(targets);
            }
        }
        let targets: rustc_hash::FxHashSet<Handle> = record
            .entity_handles
            .iter()
            .copied()
            .filter(|&handle| {
                !matches!(
                    self.session.document.get_entity(handle),
                    Some(
                        EntityType::Line(_)
                            | EntityType::Arc(_)
                            | EntityType::Circle(_)
                            | EntityType::Ellipse(_)
                            | EntityType::Spline(_)
                            | EntityType::LwPolyline(_)
                            | EntityType::Polyline2D(_)
                            | EntityType::Polyline3D(_)
                            | EntityType::Point(_)
                            | EntityType::Text(_)
                            | EntityType::Face3D(_)
                            | EntityType::Ray(_)
                            | EntityType::XLine(_)
                    ) | None
                )
            })
            .collect();
        let targets = Arc::new(targets);
        self.caches
            .content_walk_targets
            .borrow_mut()
            .insert(block, (epoch, count, Arc::clone(&targets)));
        targets
    }

    fn collect_images<T>(
        &self,
        target_block: Handle,
        frozen: Option<&HashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        viewport: Option<Handle>,
        plotting: bool,
        mut collect: impl FnMut(ImageModel, &render_graph::InstanceContext, &EntityType) -> Option<T>,
    ) -> Vec<T> {
        if self.models.images.is_empty() {
            return Vec::new();
        }
        let depth_map = self.draw_depth_map();
        let visibility_reveal = if plotting {
            HashSet::default()
        } else {
            self.visibility_reveal_handles()
        };
        // Plot/export passes draw the drawing as stored, not as walked;
        // live renders get the walk only when they show the interaction space.
        let layer_walk = (!plotting)
            .then(|| self.render_space_layer_walk(target_block, viewport))
            .flatten();
        let graph = render_graph::RenderSceneGraph::new(
            &self.session.document,
            frozen,
            annotation_scale_handle,
            all_visible,
            depth_map.as_ref(),
        )
        .with_refedit_placements(&self.caches.refedit_placements)
        .with_visibility_reveal(&visibility_reveal)
        .with_revealed((!plotting).then_some(&self.session.visibility.revealed))
        .with_layer_walk(layer_walk)
        .with_annotation_scale(self.display_settings.annotation_scale)
        .with_viewport(viewport);
        let mut models = Vec::new();
        let mut image_sources = rustc_hash::FxHashMap::default();
        let root = if self.block_edit.block_edit_block.is_none() {
            viewport.map(|viewport| render_graph::SceneRoot::Viewport {
                paper_block: self.current_layout_block_handle(),
                viewport,
                model_block: target_block,
            })
        } else {
            None
        }
        .unwrap_or_else(|| self.render_scene_root(target_block));
        let mut image_block_memo = std::collections::HashMap::new();
        let is_image = |entity: &EntityType| self.models.images.contains_key(&entity.common().handle);
        let targets = self.content_walk_targets(root.content_block());
        graph.walk_root_filtered(
            root,
            Some(&targets),
            |entity, context| {
                if plotting
                    && self
                        .session.document
                        .layers
                        .get(&context.effective_layer(&entity.common().layer))
                        .is_some_and(|layer| !layer.is_plottable)
                {
                    return false;
                }
                if context.is_instanced() {
                    return render_graph::member_leads_to_kind(
                        &self.session.document,
                        entity,
                        &mut image_block_memo,
                        &is_image,
                    );
                }
                if self.picture_hidden(entity)
                    || (plotting
                        && self
                            .session
                            .visibility
                            .object_isolation
                            .hides(entity.common().handle))
                {
                    return false;
                }
                // Skip the placements of blocks that hold no picture, as the
                // hatch walk does: they are most of a large drawing.
                let block_uses: Vec<_> =
                    render_graph::entity_render_block_uses(&self.session.document, entity, 1.0)
                        .into_iter()
                        .filter(|block_use| block_use.active)
                        .collect();
                block_uses.is_empty()
                    || block_uses.into_iter().any(|block_use| {
                        render_graph::block_contains_kind(
                            &self.session.document,
                            &block_use.insert.block_name,
                            &mut image_block_memo,
                            &is_image,
                        )
                    })
            },
            |entity, context| {
                let handle = entity.common().handle;
                let Some(model) = self.models.images.get(&handle) else {
                    return;
                };
                if self.ole_hidden(entity) {
                    return;
                }
                // A plot draws a PDF underlay's page at print resolution, not
                // at the resolution it is shown at (#2822). An image with a
                // region decoder plots from its whole picture (the screen's
                // texture packs the part in view below it); the PDF export
                // reads the part on the sheet again at the plot resolution.
                let print_model = || match entity {
                    EntityType::RasterImage(raster) if self.is_region_image(raster) => {
                        ImageModel::from_raster_image(raster)
                    }
                    _ => self.print_underlay_image(entity),
                };
                let mut placed = plotting
                    .then(print_model)
                    .flatten()
                    .unwrap_or_else(|| model.clone());
                // On a sheet the picture is scaled by the paper view: sample
                // it smoothly instead of as enlarged pixels.
                if !plotting && self.session.current_layout != "Model" {
                    placed.pixelated = false;
                }
                // Stamp the real handle: a seed can build the model before
                // the entity's handle is assigned, so the builder cannot.
                placed.entity = Some(handle);
                if context.is_instanced() {
                    for (corner, low) in placed.corners.iter_mut().zip(&mut placed.corners_low) {
                        let point = document::types::Vector3::new(
                            corner[0] as f64 + low[0] as f64,
                            corner[1] as f64 + low[1] as f64,
                            corner[2] as f64 + low[2] as f64,
                        );
                        let point = context.transform.apply(point);
                        *corner = [point.x as f32, point.y as f32, point.z as f32];
                        *low = [
                            (point.x - corner[0] as f64) as f32,
                            (point.y - corner[1] as f64) as f32,
                            (point.z - corner[2] as f64) as f32,
                        ];
                    }
                    for vertex in &mut placed.verts {
                        let point = document::types::Vector3::new(
                            vertex.pos[0] as f64 + vertex.pos_low[0] as f64,
                            vertex.pos[1] as f64 + vertex.pos_low[1] as f64,
                            vertex.pos[2] as f64 + vertex.pos_low[2] as f64,
                        );
                        let point = context.transform.apply(point);
                        vertex.pos = [point.x as f32, point.y as f32, point.z as f32];
                        vertex.pos_low = [
                            (point.x - vertex.pos[0] as f64) as f32,
                            (point.y - vertex.pos[1] as f64) as f32,
                            (point.z - vertex.pos[2] as f64) as f32,
                        ];
                    }
                    let matrix = &context.transform.matrix.m;
                    let linear = [
                        matrix[0][0].to_bits(),
                        matrix[0][1].to_bits(),
                        matrix[0][2].to_bits(),
                        matrix[1][0].to_bits(),
                        matrix[1][1].to_bits(),
                        matrix[1][2].to_bits(),
                        matrix[2][0].to_bits(),
                        matrix[2][1].to_bits(),
                        matrix[2][2].to_bits(),
                    ];
                    let source_id = *image_sources
                        .entry((handle.value(), linear))
                        .or_insert_with(crate::scene::model::instance_model::next_source_id);
                    placed.render_instance =
                        Some(crate::scene::model::instance_model::RenderInstance {
                            source_id,
                            translation: [matrix[0][3], matrix[1][3], matrix[2][3]],
                        });
                }
                if !plotting
                    && self.visibility_revealed(if context.is_instanced() {
                        context.root_handle
                    } else {
                        handle
                    })
                {
                    placed.opacity *= 0.3;
                }
                placed.draw_depth = context.draw_depth(handle, depth_map.as_ref());
                placed.backdrop = backdrop::is_backdrop_in(entity, &context.insert_path);
                models.extend(collect(placed, context, entity));
            },
        );
        models
    }

    /// Images owned by the active paper layout block only. The full-canvas
    /// sheet viewport uses this so model-block images don't bleed onto the
    /// paper sheet (mirrors `paper_canvas_hatches`).
    pub fn paper_sheet_images(&self) -> Arc<Vec<ImageModel>> {
        let layout_block = self.current_layout_block_handle();
        let frozen = self.sheet_frozen_layers();
        Arc::new(self.image_models(
            layout_block,
            frozen.as_ref(),
            self.session.paper_annotation_scale_handle(),
            self.annotation_all_visible(),
            None,
        ))
    }

    /// Bring a stale mesh list up to date by redoing only the solids and
    /// INSERTs that changed since it was built. `None` whenever that is not
    /// provably the same as a full rebuild (no replayable journal, a block's
    /// own solid or a section changed), and the caller rebuilds.
    fn patch_mesh_models(
        &self,
        key: &(Handle, String),
        target_block: Handle,
        scale: Option<Handle>,
    ) -> Option<Arc<MeshList>> {
        if self.constraint_shading_active() || self.active_live_section(target_block).is_some() {
            return None;
        }
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let (epoch, cached) = {
            let cache = self.caches.mesh_cache.borrow();
            let (epoch, arc) = cache.get(key)?;
            (*epoch, Arc::clone(arc))
        };
        let changes = self.replay_since(epoch)?;
        let mut redo: HashSet<Handle> = HashSet::default();
        let mut inserts: HashSet<Handle> = HashSet::default();
        for (handle, _) in &changes {
            if self.models.block_meshes.contains_key(handle) {
                return None;
            }
            match self.session.document.get_entity(*handle) {
                Some(EntityType::Insert(_)) => {
                    inserts.insert(*handle);
                }
                // Section objects cut the solids they cross.
                Some(EntityType::Extended(_)) => return None,
                _ => {}
            }
            redo.insert(*handle);
        }
        let mut fresh = if inserts.is_empty() {
            Vec::new()
        } else {
            self.instanced_block_meshes(
                target_block,
                None,
                scale,
                self.annotation_all_visible(),
                None,
                None,
                Some(&inserts),
            )
        };
        fresh.extend(redo.iter().filter_map(|handle| {
            let set = self.models.meshes.get(handle)?;
            self.solid_model(*handle, set, target_block, None, None, None)
        }));
        let fresh_count = fresh.len();
        let stale = |set: &MeshLodSet| {
            set.instance_handle
                .or_else(|| set.entity_handle())
                .is_some_and(|handle| redo.contains(&handle))
        };
        let arc = if fresh.is_empty() && !cached.iter().any(|set| stale(set)) {
            cached
        } else {
            let mut models: MeshList =
                cached.iter().filter(|set| !stale(set)).cloned().collect();
            models.extend(fresh.into_iter().map(Arc::new));
            Arc::new(models)
        };
        self.caches.mesh_cache
            .borrow_mut()
            .insert(key.clone(), (self.epochs.geometry_epoch, Arc::clone(&arc)));
        if let Some(started) = started {
            crate::perf_record!(
                "[perf] mesh-models patch={:.1}ms hosts={} fresh={} models={}",
                started.elapsed().as_secs_f64() * 1000.0,
                redo.len(),
                fresh_count,
                arc.len(),
            );
        }
        Some(arc)
    }

    pub fn meshes_arc(&self) -> Arc<MeshList> {
        if self.constraint_shading_active() {
            let _ = self.block_constraint_report(self.block_edit.block_edit_block.unwrap());
        }
        let target_block = self.content_render_block_handle();
        let key = (
            target_block,
            if self.constraint_shading_active() {
                format!("{}:constraint-status", self.session.current_layout)
            } else {
                self.session.current_layout.clone()
            },
        );
        {
            let reuse = {
                let mesh_memo = RefCell::new(std::collections::HashMap::new());
                let hosts: std::cell::OnceCell<HashSet<Handle>> = std::cell::OnceCell::new();
                let cache = self.caches.mesh_cache.borrow();
                match cache.get(&key) {
                    // Top-level solids seed self.models.meshes; the instanced_block part
                    // is driven by INSERTs, so an INSERT edit (e.g. a move) must
                    // also invalidate. Block-definition edits route through
                    // bump_geometry (a full delta) and invalidate regardless.
                    // An INSERT can only place a mesh when a block it uses,
                    // directly or nested, holds one; moving an INSERT of plain
                    // geometry keeps this warm.
                    Some((cached_epoch, arc))
                        if self.category_cache_valid(*cached_epoch, CACHE_CATEGORY_MESH, |h| {
                            self.models.meshes.contains_key(&h)
                                // An INSERT that placed solids before the
                                // edit (repointed to a plain block).
                                || hosts
                                    .get_or_init(|| {
                                        arc.iter().filter_map(|set| set.instance_handle).collect()
                                    })
                                    .contains(&h)
                                || match self.session.document.get_entity(h) {
                                    Some(entity @ EntityType::Insert(_)) => {
                                        !self.models.block_meshes.is_empty()
                                            && render_graph::entity_render_block_uses(
                                                &self.session.document,
                                                entity,
                                                self.display_settings.annotation_scale,
                                            )
                                            .into_iter()
                                            .filter(|block_use| block_use.active)
                                            .any(|block_use| {
                                                render_graph::block_contains_mesh(
                                                    &self.session.document,
                                                    &block_use.insert.block_name,
                                                    &mut mesh_memo.borrow_mut(),
                                                )
                                            })
                                    }
                                    Some(EntityType::Extended(extended)) => matches!(
                                        extended.data,
                                        document::entities::ExtendedEntityData::SectionObject(_)
                                    ),
                                    _ => false,
                                }
                        }) =>
                    {
                        Some(Arc::clone(arc))
                    }
                    _ => None,
                }
            };
            if let Some(arc) = reuse {
                if let Some((e, _)) = self.caches.mesh_cache.borrow_mut().get_mut(&key) {
                    *e = self.epochs.geometry_epoch;
                }
                return arc;
            }
        }
        let scale = if self.session.current_layout == "Model" {
            self.displayed_annotation_scale_handle()
        } else {
            self.session.paper_annotation_scale_handle()
        };
        if let Some(arc) = self.patch_mesh_models(&key, target_block, scale) {
            return arc;
        }
        let rebuild_started = crate::perf::enabled().then(iced::time::Instant::now);
        let mut models = self.mesh_models(
            target_block,
            None,
            scale,
            self.annotation_all_visible(),
            None,
        );
        self.shade_constraint_meshes(target_block, &mut models);
        if let Some(started) = rebuild_started {
            crate::perf_record!(
                "[perf] mesh-models rebuild={:.1}ms models={}",
                started.elapsed().as_secs_f64() * 1000.0,
                models.len(),
            );
        }
        let arc = mesh_list(models);
        self.caches.mesh_cache
            .borrow_mut()
            .insert(key, (self.epochs.geometry_epoch, Arc::clone(&arc)));
        arc
    }

    /// Block rendered by model-content viewports. Paper layout entities belong
    /// only to the sheet viewport; floating paper viewports always show model
    /// space. BEDIT is the sole exception and renders the edited block itself.
    fn content_render_block_handle(&self) -> Handle {
        self.block_edit.block_edit_block
            .filter(|block| !block.is_null())
            .unwrap_or_else(|| self.model_space_block_handle())
    }

    fn render_scene_root(&self, block: Handle) -> render_graph::SceneRoot {
        let role = if self.block_edit.block_edit_block == Some(block) {
            render_graph::BlockRootRole::DefinitionEdit
        } else if block == self.model_space_block_handle() {
            render_graph::BlockRootRole::ModelSpace
        } else {
            render_graph::BlockRootRole::PaperSpace
        };
        render_graph::SceneRoot::Block(render_graph::BlockRoot {
            record: block,
            role,
        })
    }

    pub fn interaction_block_handle(&self) -> Handle {
        if self.block_edit.block_edit_block.is_none() && self.session.active_viewport.is_some() {
            self.model_space_block_handle()
        } else {
            self.current_layout_block_handle()
        }
    }

    fn interaction_viewport_frozen_layers(&self) -> Option<&[Handle]> {
        if self.block_edit.block_edit_block.is_some() {
            return None;
        }
        let handle = self.session.active_viewport?;
        match self.session.document.get_entity(handle) {
            Some(EntityType::Viewport(viewport)) => Some(&viewport.frozen_layers),
            _ => None,
        }
    }

    fn interaction_space_key(&self) -> u64 {
        let base = self.interaction_space_base_key();
        // Fold the session LAYWALK set in like the viewport freeze fold:
        // render caches keyed here must never reuse an un-walked build.
        let walk = Self::layer_walk_sig(self.session.visibility.layer_walk.visible.get(&base));
        base ^ walk.rotate_left(11)
    }

    /// The space identity WITHOUT any walk: block ^ viewport ^ per-viewport
    /// freeze. `LayerWalkState` entries are keyed by this value, so a walk
    /// can be set or cleared without ever moving the key it lives under.
    /// During block edit the viewport is ignored, so a walk stored under this
    /// key applies to the edited block space — matching the other gates.
    fn interaction_space_base_key(&self) -> u64 {
        let block = self.interaction_block_handle().value();
        let viewport = self
            .session.active_viewport
            .filter(|_| self.block_edit.block_edit_block.is_none())
            .map_or(0, |handle| handle.value());
        let frozen = self
            .interaction_viewport_frozen_layers()
            .map_or(0, |layers| {
                layers
                    .iter()
                    .fold(layers.len() as u64, |signature, handle| {
                        signature ^ handle.value().wrapping_mul(0x9E37_79B9_7F4A_7C15)
                    })
            });
        block ^ viewport.rotate_left(29) ^ frozen.rotate_left(47)
    }

    /// Order-independent signature of an optional walk set, folded like the
    /// frozen-set folds so iteration order cannot change a cache key. `None`
    /// and the empty set differ: a hide-everything walk never aliases the
    /// un-walked key.
    fn layer_walk_sig(walk: Option<&HashSet<Handle>>) -> u64 {
        let Some(visible) = walk else {
            return 0;
        };
        visible
            .iter()
            .fold(visible.len() as u64 + 1, |signature, handle| {
                signature ^ handle.value().wrapping_mul(0x9E37_79B9_7F4A_7C15)
            })
    }

    /// The walk set governing the current interaction space, if any. An
    /// empty set is a valid walk (it hides every layered entity).
    fn interaction_layer_walk(&self) -> Option<&HashSet<Handle>> {
        // Asked once per entity by every visibility gate: without any walk,
        // skip the space key, whose layout lookup scans every object.
        if self.session.visibility.layer_walk.visible.is_empty() {
            return None;
        }
        self.session.visibility.layer_walk
            .visible
            .get(&self.interaction_space_base_key())
    }

    /// Walk set for a render of `block` seen through `viewport` (`None` =
    /// the sheet / tiles directly). Only the current interaction space
    /// carries a walk: a graph that serves a foreign viewport or an export
    /// pass must keep drawing the un-walked content.
    pub fn render_space_layer_walk(
        &self,
        block: Handle,
        viewport: Option<Handle>,
    ) -> Option<&HashSet<Handle>> {
        let walk = self.interaction_layer_walk()?;
        let interaction_viewport = self
            .session.active_viewport
            .filter(|_| self.block_edit.block_edit_block.is_none());
        if viewport.filter(|handle| !handle.is_null()) != interaction_viewport {
            return None;
        }
        (block == self.interaction_block_handle()).then_some(walk)
    }

    /// Public handle on the key the LAYWALK state is stored under (see
    /// `interaction_space_base_key`): stable with and without an active walk,
    /// so the app can set / clear / compare space identities.
    /// The space as picking fills sees it: what the fills of block references
    /// and the fill pick index are built from. An entered viewport counts
    /// through its frozen layers, the layer walk and the scale it shows, not
    /// by itself, so a viewport freezing nothing reuses the model's (built
    /// while the drawing opened) instead of walking every reference again on
    /// the first hover in it (~115 ms).
    fn interaction_fill_space_key(&self) -> u64 {
        let base = self.interaction_space_base_key();
        let frozen = self.interaction_viewport_frozen_layers().map_or(0, |layers| {
            layers.iter().fold(layers.len() as u64, |signature, handle| {
                signature ^ handle.value().wrapping_mul(0x9E37_79B9_7F4A_7C15)
            })
        });
        let walk = Self::layer_walk_sig(self.session.visibility.layer_walk.visible.get(&base));
        let scale = self.interaction_annotation_scale_handle().map_or(0, |handle| handle.value());
        self.interaction_block_handle().value()
            ^ frozen.rotate_left(47)
            ^ walk.rotate_left(11)
            ^ scale.rotate_left(23)
            ^ u64::from(self.annotation_all_visible()).rotate_left(5)
            ^ u64::from(self.display_settings.annotation_scale.to_bits()).rotate_left(37)
    }

    pub fn interaction_space_key_pub(&self) -> u64 {
        self.interaction_space_base_key()
    }

    /// The entity handles of the block record being interacted with: model
    /// space, or the current layout's paper-space block. Per-layer actions
    /// (LAYWALK's zoom and select) work on this set, never on block-definition
    /// geometry.
    pub fn interaction_space_handles(&self) -> Vec<Handle> {
        let block = self.interaction_block_handle();
        self.session.document
            .block_records
            .iter()
            .find(|record| record.handle == block)
            .map(|record| record.entity_handles.clone())
            .unwrap_or_default()
    }

    /// Whether the current interaction space is walked.
    pub fn layer_walk_active_for_current_space(&self) -> bool {
        self.session.visibility.layer_walk
            .visible
            .contains_key(&self.interaction_space_base_key())
    }

    /// Convenience clone of the current space's walk set for snapshot/undo-free restores.
    pub fn current_space_walk_visible(&self) -> Option<HashSet<Handle>> {
        self.session.space_layer_walk(self.interaction_space_base_key())
            .cloned()
    }

    /// True when the current space's walk hides this layer — the predicate
    /// every visibility gate ANDs in next to its off/frozen test. No set,
    /// or a layer outside any space (unknown record), never hides.
    pub fn layer_walk_hidden(&self, layer: Option<&document::tables::layer::Layer>) -> bool {
        let Some(layer) = layer else {
            return false;
        };
        self.interaction_layer_walk()
            .is_some_and(|walk| !walk.contains(&layer.handle))
    }

    fn interaction_layer_frozen(&self, layer: &str) -> bool {
        // The interaction-space LAYWALK hides layers like a VP freeze would,
        // so every per-viewport-freeze consumer honours it through this gate.
        if self.layer_walk_hidden(self.session.document.layers.get(layer)) {
            return true;
        }
        let Some(frozen) = self.interaction_viewport_frozen_layers() else {
            return false;
        };
        self.session.document
            .layers
            .get(layer)
            .is_some_and(|record| frozen.contains(&record.handle))
    }

    /// The meshes the pointer meets in the view it is in.
    fn interaction_meshes_arc(&self) -> Arc<MeshList> {
        let solids = self.interaction_solids_arc();
        if self.interaction_block_handle() != self.content_render_block_handle() {
            return solids;
        }
        let frozen = self.interaction_viewport_frozen_layers().unwrap_or_default().iter().copied().collect();
        let viewport = self.session.active_viewport.unwrap_or(Handle::NULL);
        self.with_arch_bodies(solids, &self.navigation_camera(), viewport, &frozen)
    }

    fn interaction_solids_arc(&self) -> Arc<MeshList> {
        let block = self.interaction_block_handle();
        if self.block_edit.block_edit_block.is_none() && block == self.model_space_block_handle() {
            let Some(frozen) = self.interaction_viewport_frozen_layers() else {
                return self.meshes_arc();
            };
            if frozen.is_empty() {
                return self.meshes_arc();
            }
            let key = self.interaction_space_key();
            if let Some((epoch, cached_key, meshes)) = self.caches.interaction_mesh_cache.borrow().as_ref()
            {
                if *epoch == self.epochs.geometry_epoch && *cached_key == key {
                    return Arc::clone(meshes);
                }
            }
            let frozen: HashSet<Handle> = frozen.iter().copied().collect();
            let viewport = self.session.active_viewport.unwrap_or(Handle::NULL);
            let meshes = self.meshes_for_viewport(viewport, &frozen);
            *self.caches.interaction_mesh_cache.borrow_mut() =
                Some((self.epochs.geometry_epoch, key, Arc::clone(&meshes)));
            return meshes;
        }
        let key = self.interaction_space_key();
        if let Some((epoch, cached_key, meshes)) = self.caches.interaction_mesh_cache.borrow().as_ref() {
            if *epoch == self.epochs.geometry_epoch && *cached_key == key {
                return Arc::clone(meshes);
            }
        }
        // Meshes on the sheet are picked where the sheet places them: at the
        // scale it stores, whatever viewport is picked.
        let meshes = mesh_list(self.mesh_models(
            block,
            None,
            self.interaction_annotation_scale_handle(),
            self.annotation_all_visible(),
            self.session.active_viewport,
        ));
        *self.caches.interaction_mesh_cache.borrow_mut() =
            Some((self.epochs.geometry_epoch, key, Arc::clone(&meshes)));
        meshes
    }

    fn mesh_pick_lookup(&self, meshes: &Arc<MeshList>) -> Arc<HashMap<Handle, Vec<u32>>> {
        let source = Arc::as_ptr(meshes) as usize;
        {
            let cache = self.caches.mesh_pick_lookup_cache.borrow();
            if let Some((ptr, weak, lookup)) = cache.as_ref() {
                if *ptr == source
                    && weak
                        .upgrade()
                        .is_some_and(|cached| Arc::ptr_eq(&cached, meshes))
                {
                    return Arc::clone(lookup);
                }
            }
        }
        let mut lookup: HashMap<Handle, Vec<u32>> = HashMap::default();
        for (index, set) in meshes.iter().enumerate() {
            let Some(handle) = set.entity_handle() else {
                continue;
            };
            lookup.entry(handle).or_default().push(index as u32);
        }
        let lookup = Arc::new(lookup);
        *self.caches.mesh_pick_lookup_cache.borrow_mut() =
            Some((source, Arc::downgrade(meshes), Arc::clone(&lookup)));
        lookup
    }

    /// The box around the vertices of each mesh `meshes` draws, in the mesh's
    /// own coordinates, by the mesh's address. A mesh with no vertices, or
    /// with one that is not finite, has none. Measured once for a mesh list:
    /// a selection box asked every solid of the drawing for its vertices on
    /// every pointer move.
    fn mesh_pick_boxes(
        &self,
        meshes: &Arc<MeshList>,
    ) -> Arc<rustc_hash::FxHashMap<usize, [glam::DVec3; 2]>> {
        let source = Arc::as_ptr(meshes) as usize;
        {
            let cache = self.caches.mesh_pick_boxes_cache.borrow();
            if let Some((ptr, weak, boxes)) = cache.as_ref() {
                if *ptr == source
                    && weak
                        .upgrade()
                        .is_some_and(|cached| Arc::ptr_eq(&cached, meshes))
                {
                    return Arc::clone(boxes);
                }
            }
        }
        let mut boxes = rustc_hash::FxHashMap::default();
        let mut measured = rustc_hash::FxHashSet::default();
        for set in meshes.iter() {
            let Some(mesh) = set.geometry_lods().first() else {
                continue;
            };
            let address = std::ptr::from_ref(mesh) as usize;
            if measured.insert(address) {
                if let Some(local) = pick::hit_test::mesh_local_box(mesh) {
                    boxes.insert(address, local);
                }
            }
        }
        let boxes = Arc::new(boxes);
        *self.caches.mesh_pick_boxes_cache.borrow_mut() =
            Some((source, Arc::downgrade(meshes), Arc::clone(&boxes)));
        boxes
    }

    /// The mesh a top-level solid is drawn with in `target_block`. `None` when
    /// its layer is off or frozen, or the solid is flagged invisible or
    /// isolated-hidden (mirroring the 2D wire path), or when its layer is
    /// frozen in the requesting viewport.
    fn solid_model(
        &self,
        handle: Handle,
        set: &MeshLodSet,
        target_block: Handle,
        frozen: Option<&HashSet<Handle>>,
        viewport: Option<Handle>,
        live_section: Option<&LiveSection>,
    ) -> Option<MeshLodSet> {
        if !self.mesh_entity_visible(handle) {
            return None;
        }
        let common = self.session.document.get_entity(handle)?.common();
        if self.entity_layer_frozen_in(handle, &common.layer, frozen)
            || !self.belongs_to_visible_block(handle, common.owner_handle, target_block)
        {
            return None;
        }
        let mut set = if let Some(section) = live_section {
            match self.sectioned_body(handle, section) {
                Ok(Some(body)) => self
                    .prepare_solid_model_display(handle, &body)
                    .map(|display| display.0)
                    .unwrap_or_else(|| set.clone()),
                Ok(None) => return None,
                Err(()) => set.clone(),
            }
        } else {
            set.clone()
        };
        if let Some(entity) = self.session.document.get_entity(handle) {
            set.backdrop = backdrop::is_backdrop(entity);
            let style = crate::scene::view::render::render_style_for_viewport(
                &self.session.document,
                entity,
                viewport,
            );
            // Colour 7 lines contrast with what the solid is drawn
            // on; shaded faces keep the colour so they still read as
            // lit. White edges on a white sheet hid a wireframe solid
            // in a layout viewport. (#1446)
            let edge = crate::scene::view::render::adapt_to_bg(style.0, self.current_bg());
            set.edge_color = Some(edge);
            let attached_material = set
                .material
                .as_ref()
                .is_some_and(|material| material.handle.is_some());
            // The object's own transparency, on top of its material's.
            let alpha = style.0[3] * set.material.as_ref().map_or(1.0, |material| material.opacity);
            for mesh in &mut set.lods {
                if !attached_material {
                    mesh.color[0..3].copy_from_slice(&style.0[0..3]);
                }
                mesh.color[3] = alpha;
            }
            if let Some(material) = set.material.as_mut() {
                if !attached_material {
                    material.diffuse[0..3].copy_from_slice(&style.0[0..3]);
                }
                material.diffuse[3] = alpha;
            }
        }
        // The style colours above took the place of the faded ones: outside the
        // working set of REFEDIT the solid fades here again (#6389). The faces
        // of one with a material of its own are still faded
        // (`recolor_meshes`), and only their edges are left.
        let bg = self.current_bg();
        let outside = self
            .session
            .visibility
            .refedit_keep
            .as_ref()
            .is_some_and(|keep| !keep.contains(&handle));
        if outside {
            let own_material = set
                .material
                .as_ref()
                .is_some_and(|material| material.handle.is_some());
            let fade = |color| {
                crate::scene::cache::block_cache::refedit_fade(
                    color,
                    bg,
                    self.display_settings.display_options,
                )
            };
            if !own_material {
                for mesh in &mut set.lods {
                    mesh.color = fade(mesh.color);
                }
                if let Some(material) = set.material.as_mut() {
                    material.diffuse = fade(material.diffuse);
                }
            }
            set.edge_color = set.edge_color.map(fade);
        }
        if self.visibility_revealed(handle) {
            let fade = |color| crate::scene::cache::block_cache::fade_toward_bg(color, bg);
            for mesh in &mut set.lods {
                mesh.color = fade(mesh.color);
            }
            if let Some(material) = set.material.as_mut() {
                material.diffuse = fade(material.diffuse);
            }
            // The edges carry their own colour now; fade them too.
            set.edge_color = set.edge_color.map(fade);
        }
        Some(set)
    }

    /// Solid-mesh set (top-level + block-instanced), optionally dropping those
    /// whose layer is frozen in a content viewport (`frozen`). `None` reproduces
    /// the full set.
    fn mesh_models(
        &self,
        target_block: Handle,
        frozen: Option<&HashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        viewport: Option<Handle>,
    ) -> Vec<MeshLodSet> {
        let live_section = self.active_live_section(target_block);
        let mut all: Vec<MeshLodSet> = self
            .models.meshes
            .iter()
            .filter_map(|(&handle, set)| {
                self.solid_model(handle, set, target_block, frozen, viewport, live_section.as_ref())
            })
            .collect();
        // Block-definition solids are instanced per INSERT of the ACTIVE space's
        // block so a block placed at an INSERT scale renders at the right size
        // (#123) — model space normally, the edited block in a BEDIT editor so
        // model-space solids don't leak into it (#261).
        all.extend(self.instanced_block_meshes(
            target_block,
            frozen,
            annotation_scale_handle,
            all_visible,
            viewport,
            live_section.as_ref(),
            None,
        ));
        all
    }

    /// The planes a live section keeps the positive side of, in model space,
    /// as `[nx, ny, nz, d]` with `n·p + d >= 0` kept: what point clouds are
    /// clipped by, as solids are cut.
    pub fn live_section_clip_planes(&self) -> Vec<[f64; 4]> {
        let Some(section) = self.active_live_section(self.model_space_block_handle()) else {
            return Vec::new();
        };
        Self::section_planes(&section.data, section.slice_depth, None)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|plane| {
                let normal = glam::DVec3::from(plane.normal()?).normalize_or_zero();
                (normal != glam::DVec3::ZERO).then(|| {
                    let d = -normal.dot(glam::DVec3::from(plane.origin));
                    [normal.x, normal.y, normal.z, d]
                })
            })
            .collect()
    }

    fn active_live_section(&self, target_block: Handle) -> Option<LiveSection> {
        if !self.has_section_objects() {
            return None;
        }
        self.session.document
            .entities()
            .filter_map(|entity| {
                let EntityType::Extended(extended) = entity else {
                    return None;
                };
                let document::entities::ExtendedEntityData::SectionObject(data) = &extended.data
                else {
                    return None;
                };
                let owner = extended.common.owner_handle;
                (data.flags & 1 != 0
                    && !extended.common.invisible
                    && (owner.is_null() || owner == target_block))
                    .then(|| LiveSection {
                        data: data.clone(),
                        slice_depth: crate::entities::extended::section_is_slice(extended).then(
                            || {
                                crate::entities::extended::section_slice_depth(extended)
                                    .unwrap_or(0.0)
                            },
                        ),
                    })
            })
            .last()
    }

    fn sectioned_body(
        &self,
        handle: Handle,
        section: &LiveSection,
    ) -> Result<Option<ocs_solid::model::Brep>, ()> {
        let body = self.section_source_body(handle).ok_or(())?;
        Self::section_body(&body, &section.data, section.slice_depth, None)
    }

    /// Build a temporary entity whose wire data matches the live-section body.
    /// The document entity stays unchanged so disabling the section restores
    /// the complete source geometry and saving never persists the clipped body.
    fn sectioned_wire_entity(
        &self,
        handle: Handle,
        section: &LiveSection,
    ) -> Result<Option<EntityType>, ()> {
        let Some(body) = self.sectioned_body(handle, section)? else {
            return Ok(None);
        };
        let (_, wires, center) = self.prepare_solid_model_display(handle, &body).ok_or(())?;
        let mut entity = self.session.document.get_entity(handle).cloned().ok_or(())?;
        let reference = document::types::Vector3::new(center[0], center[1], center[2]);
        match &mut entity {
            EntityType::Solid3D(solid) => {
                solid.point_of_reference = reference;
                solid.wires = wires;
                solid.silhouettes.clear();
            }
            EntityType::Surface(surface) => {
                surface.point_of_reference = reference;
                surface.wires = wires;
                surface.silhouettes.clear();
            }
            EntityType::Region(region) => {
                region.point_of_reference = reference;
                region.wires = wires;
                region.silhouettes.clear();
            }
            EntityType::Body(body) => {
                body.point_of_reference = reference;
                body.wires = wires;
                body.silhouettes.clear();
            }
            // The cut mesh is drawn as the solid it bounds.
            EntityType::Mesh(_) | EntityType::PolygonMesh(_) | EntityType::PolyfaceMesh(_) => {
                let mut solid = document::entities::Solid3D::new();
                solid.common = entity.common().clone();
                solid.point_of_reference = reference;
                solid.wires = wires;
                entity = EntityType::Solid3D(Box::new(solid));
            }
            _ => return Err(()),
        }
        Ok(Some(entity))
    }

    fn section_source_body(
        &self,
        handle: Handle,
    ) -> Option<std::borrow::Cow<'_, ocs_solid::model::Brep>> {
        if let Some(body) = self.models.solid_models.get(&handle) {
            return Some(std::borrow::Cow::Borrowed(body));
        }
        let body = match self.session.document.get_entity(handle) {
            Some(EntityType::Solid3D(solid)) => {
                crate::scene::convert::solid3d_tess::solid_record(solid)
            }
            Some(EntityType::Region(region)) => {
                crate::scene::convert::solid3d_tess::region_record(region)
            }
            Some(EntityType::Body(body)) => {
                crate::scene::convert::solid3d_tess::acis_record(&body.acis_data)
            }
            Some(EntityType::Surface(surface)) => {
                crate::scene::convert::solid3d_tess::surface_record(surface)
            }
            // A mesh that closes a volume is cut as the solid it bounds.
            Some(
                mesh @ (EntityType::Mesh(_)
                | EntityType::PolygonMesh(_)
                | EntityType::PolyfaceMesh(_)),
            ) => crate::entities::mesh::closed_mesh_body(mesh),
            _ => None,
        }?;
        Some(std::borrow::Cow::Owned(body))
    }

    fn section_body(
        body: &ocs_solid::model::Brep,
        data: &document::entities::SectionObjectData,
        slice_depth: Option<f64>,
        body_to_world: Option<&document::types::Transform>,
    ) -> Result<Option<ocs_solid::model::Brep>, ()> {
        let planes = Self::section_planes(data, slice_depth, body_to_world).ok_or(())?;
        let mut current = body.clone();
        for plane in planes {
            match keep_section_positive(&current, plane)? {
                Some(next) => current = next,
                None => return Ok(None),
            }
        }
        Ok(Some(current))
    }

    /// The planes bounding what section `data` keeps, each facing inward:
    /// the section plane, then the back of a slice, the ends of a boundary
    /// and the top and bottom of a volume.
    fn section_planes(
        data: &document::entities::SectionObjectData,
        slice_depth: Option<f64>,
        body_to_world: Option<&document::types::Transform>,
    ) -> Option<Vec<ocs_geom::space::Plane>> {
        let (origin, tangent, vertical, viewing) = section_frame(data)?;
        let mut planes = vec![section_plane(origin, tangent, viewing, body_to_world)?];
        if data.state == 1 && slice_depth.is_none() {
            return Some(planes);
        }

        let depth = slice_depth.unwrap_or_else(|| {
            data.vertices
                .first()
                .zip(data.back_line_vertices.first())
                .map_or(0.0, |(front, back)| {
                    (glam::DVec3::new(back.x, back.y, back.z)
                        - glam::DVec3::new(front.x, front.y, front.z))
                    .dot(viewing)
                    .abs()
                })
        });
        if depth <= 1e-12 {
            return Some(planes);
        }
        planes.push(section_plane(
            origin + viewing * depth,
            tangent,
            -viewing,
            body_to_world,
        )?);
        if data.state == 1 {
            return Some(planes);
        }

        let first = data.vertices.first()?;
        let last = data.vertices.last()?;
        let first = glam::DVec3::new(first.x, first.y, first.z);
        let last = glam::DVec3::new(last.x, last.y, last.z);
        if (last - first).length() <= 1e-12 {
            return Some(planes);
        }
        planes.push(section_plane(first, vertical, tangent, body_to_world)?);
        planes.push(section_plane(last, vertical, -tangent, body_to_world)?);
        if data.state != 4 {
            return Some(planes);
        }

        planes.push(section_plane(
            origin - vertical * data.bottom_height,
            tangent,
            vertical,
            body_to_world,
        )?);
        planes.push(section_plane(
            origin + vertical * data.top_height,
            tangent,
            -vertical,
            body_to_world,
        )?);
        Some(planes)
    }

    /// Whether a top-level object in the current space can be picked right
    /// now. Mirrors the visibility predicate the resident wire build uses, so
    /// a selection command can never add an object the canvas does not draw.
    pub fn entity_pickable(&self, handle: Handle) -> bool {
        let Some(entity) = self.session.document.get_entity(handle) else {
            return false;
        };
        let frozen = self.interaction_viewport_frozen_layers().unwrap_or_default();
        self.entity_pickable_in_view(
            handle,
            entity,
            |handle| frozen.contains(&handle),
            || (self.pick_annotation_scale(), self.annotation_all_visible()),
        )
    }

    fn pick_annotation_scale(&self) -> Option<Handle> {
        if self.session.current_layout == "Model" {
            self.displayed_annotation_scale_handle()
        } else {
            self.session.paper_annotation_scale_handle()
        }
    }

    fn entity_pickable_in_view(
        &self,
        handle: Handle,
        entity: &EntityType,
        frozen: impl Fn(Handle) -> bool,
        annotation: impl FnOnce() -> (Option<Handle>, bool),
    ) -> bool {
        let c = entity.common();
        if matches!(entity, EntityType::Block(_) | EntityType::BlockEnd(_)) {
            return false;
        }
        if self.display_entity_invisible(c) || self.entity_temporarily_hidden(handle) {
            return false;
        }
        let layer = self.session.document.layers.get(&c.layer);
        if (layer
            .map(|l| l.flags.off || l.flags.frozen)
            .unwrap_or(false)
            || self.layer_walk_hidden(layer))
            && !self.session.is_revealed(handle)
        {
            return false;
        }
        if frozen(c.handle) || layer.is_some_and(|layer| frozen(layer.handle)) {
            return false;
        }
        let (scale, all_visible) = annotation();
        !crate::scene::annotative::annotative_offscale_for(
            &self.session.document,
            c,
            scale,
            all_visible,
        )
    }

    /// True when `layer` is turned off or frozen — entities on it never render.
    /// Whether `entity`'s own layer is turned off. A block reference there
    /// still draws its members on layers that are on, but it is not selected,
    /// nor kept selected, as nothing on an off layer is.
    pub(crate) fn on_layer_turned_off(&self, entity: &EntityType) -> bool {
        self.session
            .document
            .layers
            .get(&entity.common().layer)
            .is_some_and(|layer| layer.flags.off)
    }

    /// Also true when the current space's LAYWALK set omits it: every hatch /
    /// fill / mesh consumer funnels through here, so the walk hides them too.
    fn layer_hidden(&self, layer: &str) -> bool {
        layer_hidden_in(&self.session.document, self.interaction_layer_walk(), layer)
    }

    /// Handles hidden inside content viewport `vp`: its VP-frozen layers plus
    /// model-space references bound to another viewport (Inventor drawing
    /// views overlap in model space; each is drawn only in its own viewport).
    /// Entity and layer handles never collide, so both ride the same set and
    /// its cache signature.
    pub fn viewport_hidden_handles(&self, vp: Handle) -> HashSet<Handle> {
        let mut hidden: HashSet<Handle> = match self.session.document.get_entity(vp) {
            Some(EntityType::Viewport(v)) => v.frozen_layers.iter().copied().collect(),
            _ => HashSet::default(),
        };
        if self
            .session.document
            .classes
            .get_by_name("ACIDBLOCKREFERENCE")
            .is_some()
        {
            hidden.extend(
                self.view_rep_references()
                    .iter()
                    .filter(|(_, bound)| *bound != vp)
                    .map(|&(handle, _)| handle),
            );
        }
        hidden
    }

    /// Model-space INSERTs carrying a view-representation binding, cached for
    /// the current geometry epoch. Any entity add/remove/modify bumps the
    /// epoch, so a new or rebound reference is picked up on the next call; the
    /// model-space block handle is part of the key because a structure-only
    /// undo can swap it without touching geometry.
    fn view_rep_references(&self) -> Arc<Vec<(Handle, Handle)>> {
        let model = self.model_space_block_handle();
        if let Some((epoch, cached_model, references)) =
            self.caches.view_rep_reference_cache.borrow().as_ref()
        {
            if *epoch == self.epochs.geometry_epoch && *cached_model == model {
                return Arc::clone(references);
            }
        }
        let references: Vec<(Handle, Handle)> = self
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                EntityType::Insert(insert) if insert.common.owner_handle == model => insert
                    .view_rep_handle
                    .map(|bound| (insert.common.handle, bound)),
                _ => None,
            })
            .collect();
        let references = Arc::new(references);
        *self.caches.view_rep_reference_cache.borrow_mut() =
            Some((self.epochs.geometry_epoch, model, Arc::clone(&references)));
        references
    }

    /// True when `layer`'s handle is in a content viewport's per-viewport
    /// frozen-layer set (VP freeze). Mirrors the wire path's test in
    /// [`Scene::resident_entity_visible`] so fills / images / meshes hide on the
    /// same layers wires do. `None` / empty set → never frozen.
    fn layer_frozen_in(&self, layer: &str, frozen: Option<&HashSet<Handle>>) -> bool {
        // LAYWALK rides the same gate: consumers of VP freeze (fills, plot
        // fills, meshes) hide walked-out layers as if the viewport froze them.
        if self.layer_walk_hidden(self.session.document.layers.get(layer)) {
            return true;
        }
        match frozen {
            Some(fz) if !fz.is_empty() => self
                .session.document
                .layers
                .get(layer)
                .map(|l| fz.contains(&l.handle))
                .unwrap_or(false),
            _ => false,
        }
    }

    /// Order-independent signature of a per-viewport frozen-layer set, so
    /// viewports that freeze the same layers share one cached filtered fill /
    /// image / mesh set. Matches the fold the resident wire cache uses.
    fn frozen_layers_sig(frozen: &HashSet<Handle>) -> u64 {
        let mut sig: u64 = frozen.len() as u64;
        for h in frozen.iter() {
            sig ^= h.value().wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
        sig
    }

    fn viewport_style_key(&self, viewport: Option<Handle>) -> u64 {
        let Some(viewport) = viewport.filter(|handle| handle.is_valid()) else {
            return 0;
        };
        let stale = self
            .caches.viewport_style_override_cache
            .borrow()
            .as_ref()
            .map(|(epoch, _)| *epoch != self.epochs.geometry_epoch)
            .unwrap_or(true);
        if stale {
            use document::objects::KnownXRecordKind;
            let kinds = [
                KnownXRecordKind::LayerViewportAlphaOverride,
                KnownXRecordKind::LayerViewportColorOverride,
                KnownXRecordKind::LayerViewportLinetypeOverride,
                KnownXRecordKind::LayerViewportLineweightOverride,
            ];
            let mut overridden = HashSet::default();
            for layer in self.session.document.layers.iter() {
                for kind in kinds {
                    overridden.extend(
                        self.session.document
                            .layer_viewport_overrides(layer.handle, kind)
                            .into_iter()
                            .map(|(handle, _)| handle),
                    );
                }
            }
            *self.caches.viewport_style_override_cache.borrow_mut() =
                Some((self.epochs.geometry_epoch, overridden));
        }
        self.caches.viewport_style_override_cache
            .borrow()
            .as_ref()
            .is_some_and(|(_, overridden)| overridden.contains(&viewport))
            .then_some(viewport.value())
            .unwrap_or(0)
    }

    /// Hatch / 2-D-solid fills for a content viewport, with its frozen layers
    /// removed. Cached per frozen-set signature (viewports sharing a frozen set
    /// share the build). No frozen layers → the shared unfiltered set.
    pub fn hatch_models_for_viewport(
        &self,
        viewport: Handle,
        frozen: &HashSet<Handle>,
        tint_selected: bool,
    ) -> Arc<Vec<HatchModel>> {
        let tint_selected = tint_selected && self.session.current_layout != "Model";
        if viewport.is_null() && frozen.is_empty() {
            return self.hatch_models_arc_for_view(tint_selected);
        }
        let target_block = self.content_render_block_handle();
        let scale = self.viewport_scale_handle(viewport).filter(|_| self.fills_follow_scale());
        let all_visible = self.annotation_all_visible();
        let context_sig = scale.map_or(0, |handle| handle.value())
            ^ u64::from(all_visible).rotate_left(61)
            ^ self.viewport_style_key(Some(viewport)).rotate_left(23);
        let layer_walk =
            self.render_space_layer_walk(target_block, (!viewport.is_null()).then_some(viewport));
        let sig = Self::frozen_layers_sig(frozen) ^ context_sig ^ Self::layer_walk_sig(layer_walk);
        let key = (target_block, self.session.current_layout.clone(), sig);
        let sel = if tint_selected {
            self.selected_hatch_sig()
        } else {
            0
        };
        // Still the answer while no fill and no block reference changed: an
        // edit of a line used to rebuild and upload every viewport's fills.
        // Any changed INSERT counts, whatever block it now shows, since it
        // may have placed fills before.
        let reuse = match self.caches.frozen_hatch_cache.borrow().get(&key) {
            Some((e, s, arc))
                if *s == sel
                    && self.category_cache_valid(
                        *e,
                        CACHE_CATEGORY_HATCH | CACHE_CATEGORY_INSERT_HATCH,
                        |h| {
                            self.models.hatches.contains_key(&h)
                                || matches!(
                                    self.session.document.get_entity(h),
                                    Some(EntityType::Insert(_))
                                )
                        },
                    ) =>
            {
                Some(Arc::clone(arc))
            }
            _ => None,
        };
        if let Some(arc) = reuse {
            if let Some((e, _, _)) = self.caches.frozen_hatch_cache.borrow_mut().get_mut(&key) {
                *e = self.epochs.geometry_epoch;
            }
            return arc;
        }
        let spec = ViewSpec { all_visible, ..self.view_spec(target_block, None, scale, Some(frozen), Some(viewport)) };
        let built = self.synced_hatch_models(&spec, tint_selected);
        // A viewport whose scale, frozen layers and overrides change none of
        // its fills draws the very set another viewport keeps: that set is
        // shared, so its buffers are uploaded once for the sheet (each
        // viewport at another scale kept and uploaded a copy of its own).
        let shared = self.caches.frozen_hatch_cache.borrow().iter().find_map(|(other, (epoch, other_sel, fills))| {
            (other.0 == target_block
                && other.1 == self.session.current_layout
                && *other_sel == sel
                && *epoch == self.epochs.geometry_epoch
                && same_fills(fills, &built))
            .then(|| Arc::clone(fills))
        });
        let arc = shared.unwrap_or_else(|| Arc::new(built));
        self.caches.frozen_hatch_cache
            .borrow_mut()
            .insert(key, (self.epochs.geometry_epoch, sel, Arc::clone(&arc)));
        arc
    }

    /// Wipeout fills for a content viewport, with its frozen layers removed.
    pub fn wipeout_models_for_viewport(
        &self,
        viewport: Handle,
        frozen: &HashSet<Handle>,
    ) -> Arc<Vec<HatchModel>> {
        if viewport.is_null() && frozen.is_empty() {
            return self.wipeout_models_arc();
        }
        let target_block = self.content_render_block_handle();
        let scale = self.viewport_scale_handle(viewport);
        let paper_masks = self.paper_mask_sig(target_block, scale);
        let scale = scale.filter(|_| paper_masks != 0 || self.fills_follow_scale());
        let all_visible = self.annotation_all_visible();
        let context_sig = paper_masks.rotate_left(17)
            ^ scale.map_or(0, |handle| handle.value())
            ^ u64::from(all_visible).rotate_left(61);
        let layer_walk =
            self.render_space_layer_walk(target_block, (!viewport.is_null()).then_some(viewport));
        let sig = Self::frozen_layers_sig(frozen) ^ context_sig ^ Self::layer_walk_sig(layer_walk);
        let key = (target_block, self.session.current_layout.clone(), sig);
        {
            let reuse = match self.caches.frozen_wipeout_cache.borrow().get(&key) {
                Some((cached_epoch, arc))
                    if self.wipeout_cache_current(*cached_epoch, arc.is_empty()) =>
                {
                    Some(Arc::clone(arc))
                }
                _ => None,
            };
            if let Some(arc) = reuse {
                // Carry the entry forward, as the model-space path does: left
                // at its original epoch it would eventually fall below
                // `geometry_journal_floor`, where no delta can be replayed and
                // every later edit rebuilds it again.
                if let Some((e, _)) = self.caches.frozen_wipeout_cache.borrow_mut().get_mut(&key) {
                    *e = self.epochs.geometry_epoch;
                }
                return arc;
            }
        }
        let built = self.wipeout_models(
            target_block,
            Some(frozen),
            scale,
            all_visible,
            (!viewport.is_null()).then_some(viewport),
        );
        // As for the fills: a viewport whose wipeouts are another's draws
        // that set, so the sheet uploads it once.
        let shared = self.caches.frozen_wipeout_cache.borrow().iter().find_map(|(other, (epoch, wipeouts))| {
            (other.0 == target_block
                && other.1 == self.session.current_layout
                && *epoch == self.epochs.geometry_epoch
                && same_fills(wipeouts, &built))
            .then(|| Arc::clone(wipeouts))
        });
        let arc = shared.unwrap_or_else(|| Arc::new(built));
        self.caches.frozen_wipeout_cache
            .borrow_mut()
            .insert(key, (self.epochs.geometry_epoch, Arc::clone(&arc)));
        arc
    }

    /// Each point cloud the content of `target_block` shows, through blocks,
    /// with the `frozen` layers and the objects hidden for now left out:
    /// its handle, its data, the colour Object Color stylization draws it
    /// in, and the block's transform when it is in one.
    fn each_point_cloud(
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

    /// Image / OLE models for a content viewport, with its frozen layers removed.
    pub fn images_for_viewport(
        &self,
        viewport: Handle,
        frozen: &HashSet<Handle>,
    ) -> Arc<Vec<ImageModel>> {
        if viewport.is_null() && frozen.is_empty() {
            return self.images_arc();
        }
        let images = self.base_images_for_viewport(viewport, frozen);
        #[cfg(not(target_arch = "wasm32"))]
        let images = self.viewport_display(viewport, images);
        images
    }

    fn base_images_for_viewport(
        &self,
        viewport: Handle,
        frozen: &HashSet<Handle>,
    ) -> Arc<Vec<ImageModel>> {
        let target_block = self.content_render_block_handle();
        let scale = self.viewport_scale_handle(viewport).filter(|_| self.solids_follow_scale());
        let all_visible = self.annotation_all_visible();
        let context_sig = scale.map_or(0, |handle| handle.value())
            ^ u64::from(all_visible).rotate_left(61)
            ^ self.viewport_style_key(Some(viewport)).rotate_left(23);
        // The walked (interaction) viewport must not share its build with a
        // frozen-set twin that renders un-walked.
        let layer_walk =
            self.render_space_layer_walk(target_block, (!viewport.is_null()).then_some(viewport));
        let sig = Self::frozen_layers_sig(frozen) ^ context_sig ^ Self::layer_walk_sig(layer_walk);
        let key = (target_block, sig);
        // Kept across edits that touch no image, as the model-space list is.
        let reuse = match self.caches.frozen_image_cache.borrow().get(&key) {
            Some((e, arc))
                if self.category_cache_valid(*e, CACHE_CATEGORY_IMAGE, |h| {
                    self.affects_image_cache(h)
                }) =>
            {
                Some(Arc::clone(arc))
            }
            _ => None,
        };
        if let Some(arc) = reuse {
            if let Some((e, _)) = self.caches.frozen_image_cache.borrow_mut().get_mut(&key) {
                *e = self.epochs.geometry_epoch;
            }
            return arc;
        }
        let arc = Arc::new(self.image_models(
            target_block,
            Some(frozen),
            scale,
            all_visible,
            Some(viewport),
        ));
        self.caches.frozen_image_cache
            .borrow_mut()
            .insert(key, (self.epochs.geometry_epoch, Arc::clone(&arc)));
        arc
    }

    /// Solid meshes for a content viewport, with its frozen layers removed.
    pub fn meshes_for_viewport(
        &self,
        viewport: Handle,
        frozen: &HashSet<Handle>,
    ) -> Arc<MeshList> {
        if viewport.is_null() && frozen.is_empty() {
            return self.meshes_arc();
        }
        let target_block = self.content_render_block_handle();
        let scale = self.viewport_scale_handle(viewport).filter(|_| self.solids_follow_scale());
        let all_visible = self.annotation_all_visible();
        let context_sig = scale.map_or(0, |handle| handle.value())
            ^ u64::from(all_visible).rotate_left(61)
            ^ self.viewport_style_key(Some(viewport)).rotate_left(23);
        let layer_walk =
            self.render_space_layer_walk(target_block, (!viewport.is_null()).then_some(viewport));
        let sig = Self::frozen_layers_sig(frozen) ^ context_sig ^ Self::layer_walk_sig(layer_walk);
        let key = (target_block, self.session.current_layout.clone(), sig);
        // Still the answer while no solid and no reference that may place one
        // changed, as for the view's own list (`meshes_arc`): an edit of a
        // line or a layer switched off rebuilt every viewport's solids
        // (~60 ms each on a large sheet).
        let reuse = {
            let mesh_memo = RefCell::new(std::collections::HashMap::new());
            match self.caches.frozen_mesh_cache.borrow().get(&key) {
                Some((cached_epoch, arc))
                    if self.category_cache_valid(*cached_epoch, CACHE_CATEGORY_MESH, |h| {
                        self.models.meshes.contains_key(&h)
                            || arc.iter().any(|set| set.instance_handle == Some(h))
                            || match self.session.document.get_entity(h) {
                                Some(entity @ EntityType::Insert(_)) => {
                                    !self.models.block_meshes.is_empty()
                                        && render_graph::entity_render_block_uses(
                                            &self.session.document,
                                            entity,
                                            self.display_settings.annotation_scale,
                                        )
                                        .into_iter()
                                        .filter(|block_use| block_use.active)
                                        .any(|block_use| {
                                            render_graph::block_contains_mesh(
                                                &self.session.document,
                                                &block_use.insert.block_name,
                                                &mut mesh_memo.borrow_mut(),
                                            )
                                        })
                                }
                                Some(EntityType::Extended(extended)) => matches!(
                                    extended.data,
                                    document::entities::ExtendedEntityData::SectionObject(_)
                                ),
                                _ => false,
                            }
                    }) =>
                {
                    Some(Arc::clone(arc))
                }
                _ => None,
            }
        };
        if let Some(arc) = reuse {
            if let Some((e, _)) = self.caches.frozen_mesh_cache.borrow_mut().get_mut(&key) {
                *e = self.epochs.geometry_epoch;
            }
            return arc;
        }
        let arc = mesh_list(self.mesh_models(
            target_block,
            Some(frozen),
            scale,
            all_visible,
            Some(viewport),
        ));
        self.caches.frozen_mesh_cache
            .borrow_mut()
            .insert(key, (self.epochs.geometry_epoch, Arc::clone(&arc)));
        arc
    }

    /// True when `handle`'s entity sits on a locked layer, or is a point cloud
    /// locked on its own. Locked objects stay visible and snappable, and
    /// selectable unless PICKLOCKED is off; mutation paths must skip them.
    pub fn is_layer_locked(&self, handle: Handle) -> bool {
        let Some(entity) = self.session.document.get_entity(handle) else {
            return false;
        };
        is_locked_point_cloud(entity)
            || (self
                .session.document
                .layers
                .get(&entity.common().layer)
                .is_some_and(|l| l.is_locked())
                && !self.session.is_revealed(handle))
            // REFEDIT with "Lock objects not in working set": only the
            // working set can be edited.
            || (self.session.visibility.refedit_lock
                && self
                    .session.visibility.refedit_keep
                    .as_ref()
                    .is_some_and(|keep| !keep.contains(&handle)))
    }

    /// API v18 selectable-custom owner-stamp flag. Unlike reference-only,
    /// this never affects hit-testing or ordinary selection.
    pub fn native_edit_disabled(&self, handle: Handle) -> bool {
        self.session.document
            .get_entity(handle)
            .is_some_and(crate::entities::owner_stamp::native_edit_disabled)
    }

    /// File-backed visibility shared by top-level and block-definition meshes.
    /// Object isolation is intentionally absent: a retained INSERT must retain
    /// every visible child of its block definition.
    fn mesh_definition_entity_visible(&self, handle: Handle) -> bool {
        let Some(c) = self.session.document.get_entity(handle).map(|e| e.common()) else {
            return false;
        };
        if self.display_entity_invisible(c) {
            return false;
        }
        !self.entity_layer_hidden(handle, &c.layer)
    }

    /// Visibility test for a top-level solid mesh entity, mirroring the direct
    /// 2D wire path.
    fn mesh_entity_visible(&self, handle: Handle) -> bool {
        if !self.mesh_definition_entity_visible(handle) {
            return false;
        }
        if self.entity_temporarily_hidden(handle) {
            return false;
        }
        true
    }

    /// The box of a solid in a block definition, as that has it, by what is drawn of it.
    pub fn block_solid_bounds(&self, handle: Handle) -> Option<([f64; 3], [f64; 3])> {
        let set = self.models.block_meshes.get(&handle)?;
        let ([x0, y0, x1, y1], [z0, z1]) = (set.world_aabb, set.z_aabb);
        Some(([x0, y0, z0].map(f64::from), [x1, y1, z1].map(f64::from)))
    }

    /// One transformed mesh per block-definition solid instance reached from an
    /// INSERT owned by `layout_block`. Nested INSERTs accumulate their
    /// transform. Empty when no block solids exist. (#123)
    fn instanced_block_meshes(
        &self,
        layout_block: Handle,
        frozen: Option<&HashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        viewport: Option<Handle>,
        live_section: Option<&LiveSection>,
        // `Some`: only the placements of these INSERTs, as when patching a
        // cached list after they changed.
        targets: Option<&HashSet<Handle>>,
    ) -> Vec<MeshLodSet> {
        if self.models.block_meshes.is_empty() {
            return Vec::new();
        }
        // A drawing whose solids sit in blocks this space never references
        // walked every reference of it to find nothing (~60 ms on each list
        // asked for: a sheet, each viewport). Ask its references first.
        if targets.is_none() {
            let document = &self.session.document;
            let mut memo = std::collections::HashMap::new();
            let members = self.block_members();
            let places_meshes = members.1.get(&layout_block).is_none_or(|handles| {
                handles.iter().any(|&handle| match document.get_entity(handle) {
                    Some(entity @ EntityType::Insert(_)) => {
                        render_graph::entity_render_block_uses(
                            document,
                            entity,
                            self.display_settings.annotation_scale,
                        )
                        .into_iter()
                        .filter(|block_use| block_use.active)
                        .any(|block_use| {
                            render_graph::block_contains_mesh(document, &block_use.insert.block_name, &mut memo)
                        })
                    }
                    _ => false,
                })
            });
            drop(members);
            if !places_meshes {
                return Vec::new();
            }
        }
        let depth_map = self.draw_depth_map();
        let visibility_reveal = self.visibility_reveal_handles();
        let layer_walk = self.render_space_layer_walk(layout_block, viewport);
        let graph = render_graph::RenderSceneGraph::new(
            &self.session.document,
            frozen,
            annotation_scale_handle,
            all_visible,
            depth_map.as_ref(),
        )
        .with_refedit_placements(&self.caches.refedit_placements)
        .with_visibility_reveal(&visibility_reveal)
        .with_layer_walk(layer_walk)
        .with_annotation_scale(self.display_settings.annotation_scale)
        .with_viewport(viewport);
        let mut out = Vec::new();
        // Skip block subtrees that hold no mesh at all, the way the instanced
        // hatch walk skips hatch-free ones. Without it every INSERT's whole
        // definition tree is enumerated to ask, which on a drawing whose
        // blocks carry no solids is ~795 ms spent producing nothing. The
        // presence test is memoised across instances by block name.
        let mut mesh_block_memo = std::collections::HashMap::new();
        let mut cut_solids = model::mesh_cut::CutSolids::default();
        graph.walk_root(
            self.render_scene_root(layout_block),
            |entity, context| {
                if context.is_instanced() {
                    return self.models.block_meshes.contains_key(&entity.common().handle)
                        || render_graph::member_leads_to_kind(
                            &self.session.document,
                            entity,
                            &mut mesh_block_memo,
                            &render_graph::draws_through_mesh_cache,
                        );
                }
                let handle = entity.common().handle;
                if self.entity_temporarily_hidden(handle) {
                    return false;
                }
                if !targets.is_none_or(|targets| {
                    matches!(entity, EntityType::Insert(_)) && targets.contains(&handle)
                }) {
                    return false;
                }
                // The graph walks at `self.display_settings.annotation_scale`, so the presence
                // test has to resolve representations at that same scale: at
                // a different one an annotative INSERT can resolve to another
                // block, and skipping on that answer would hide real meshes.
                let block_uses: Vec<_> = render_graph::entity_render_block_uses(
                    &self.session.document,
                    entity,
                    self.display_settings.annotation_scale,
                )
                .into_iter()
                .filter(|block_use| block_use.active)
                .collect();
                block_uses.is_empty()
                    || block_uses.into_iter().any(|block_use| {
                        render_graph::block_contains_mesh(
                            &self.session.document,
                            &block_use.insert.block_name,
                            &mut mesh_block_memo,
                        )
                    })
            },
            |entity, context| {
                if !context.is_instanced() {
                    return;
                }
                let handle = entity.common().handle;
                let Some(original) = self.models.block_meshes.get(&handle) else {
                    return;
                };
                let sectioned;
                let set = if let Some((section, body)) = live_section.and_then(|section| {
                    self.section_source_body(handle).map(|body| (section, body))
                }) {
                    match Self::section_body(
                        &body,
                        &section.data,
                        section.slice_depth,
                        Some(&context.transform),
                    ) {
                        Ok(Some(body)) => {
                            if let Some((mut mesh, _, _)) =
                                self.prepare_solid_model_display(handle, &body)
                            {
                                mesh.prepare_instance_source(handle);
                                sectioned = mesh;
                                &sectioned
                            } else {
                                original
                            }
                        }
                        Ok(None) => return,
                        Err(()) => original,
                    }
                } else {
                    original
                };
                let Some(set) = cut_solids.shown(set, context) else {
                    return;
                };
                let inherit = self.mesh_inherit_for_path(&context.insert_path);
                let own_alpha = set.display_color().map_or(1.0, |color| color[3]);
                let mut transformed = transform_block_mesh_lod_set(set, &context.transform);
                let override_color =
                    self.block_mesh_override_color(entity, handle, inherit.as_ref(), own_alpha);
                // As `solid_model` colours the edges of a solid outside a block: in the colour
                // of the object, not its material's, and colour 7 in contrast with what it is
                // drawn on. White edges hid a block's bodies on a white sheet.
                transformed.edge_color = override_color
                    .or(set.edge_color)
                    .or(set.display_color())
                    .map(|color| crate::scene::view::render::adapt_to_bg(color, self.current_bg()));
                if let Some(color) = override_color {
                    transformed.instance_color = Some(color);
                    if let Some(material) = transformed.material.as_mut() {
                        if material.handle.is_none() {
                            material.diffuse = color;
                        }
                    }
                }
                if let Some(mut material) =
                    self.block_mesh_override_material(entity, inherit.as_ref())
                {
                    // A material that takes the object's colour takes this
                    // child's, not the insert's it was resolved with.
                    if material.diffuse_by_object {
                        if let Some(own) = transformed.instance_color.or(set.display_color()) {
                            material.diffuse = [own[0], own[1], own[2], material.diffuse[3]];
                            let own = crate::scene::view::render::adapt_to_bg(own, self.current_bg());
                            material.ambient = [own[0], own[1], own[2]];
                        }
                    }
                    material.apply_to_with_face_overrides(
                        &mut transformed,
                        &self.session.document,
                        self.models.material_base_dir.as_deref(),
                    );
                }
                if self.highlights.count_display.is_some() || self.visibility_revealed(context.root_handle) {
                    let own = transformed
                        .instance_color
                        .or(set.display_color())
                        .unwrap_or([1.0; 4]);
                    let color = self.count_color(context.root_handle, own, self.current_bg());
                    transformed.instance_color = Some(color);
                    // A material pinned the edges to the object's colour.
                    if transformed.edge_color.is_some() {
                        transformed.edge_color = Some(color);
                    }
                    if let Some(material) = transformed.material.as_mut() {
                        material.diffuse = color;
                    }
                }
                transformed.edge_weight_px =
                    Some(context.style_for(&self.session.document, entity).3);
                transformed.instance_handle = Some(context.root_handle);
                transformed.instance_path = context.insert_handles();
                transformed.backdrop = backdrop::is_backdrop_in(entity, &context.insert_path);
                transformed.effective_layer = Some(std::sync::Arc::from(
                    context.effective_layer(&entity.common().layer),
                ));
                out.push(transformed);
            },
        );
        out
    }

    fn mesh_inherit_for_path(&self, path: &[DxfInsert]) -> Option<BlockMeshInherit> {
        let first = path.first()?;
        let entity = EntityType::Insert(Box::new(first.clone()));
        // The faces keep colour 7 on a light background, as those of a solid
        // outside a block do (`solid_model`): black ones show no shading
        // (#6388). The edges contrast with what they are drawn on, and the
        // materials (their ambient light) are resolved with that colour too.
        let bg = self.current_bg();
        let shown = |color| crate::scene::view::render::adapt_to_bg(color, bg);
        let insert_color =
            crate::scene::view::render::render_style_for(&self.session.document, &entity).0;
        let layer0_color =
            crate::scene::view::render::layer_render_style(&self.session.document, &first.common.layer)
                .color;
        let mut inherit = BlockMeshInherit {
            insert_color,
            layer0_color,
            insert_material: crate::scene::model::material_model::resolve_material_with_base(
                &self.session.document,
                &entity,
                shown(insert_color),
                None,
                self.models.material_base_dir.as_deref(),
            ),
            layer0_material: crate::scene::model::material_model::resolve_layer_material_with_base(
                &self.session.document,
                &first.common.layer,
                shown(layer0_color),
                self.models.material_base_dir.as_deref(),
            ),
        };
        for insert in &path[1..] {
            inherit = self.chain_mesh_inherit(insert, &inherit);
        }
        Some(inherit)
    }

    /// Background colour for the current layout (model vs paper).
    pub fn current_bg(&self) -> [f32; 4] {
        if self.session.current_layout != "Model" {
            self.view_state.paper_bg_color
        } else {
            self.view_state.bg_color
        }
    }

    /// Chain block-child colour inheritance into a nested INSERT, mirroring
    /// `expand_insert`: ByBlock keeps the parent source; a nested insert on
    /// layer "0" with ByLayer colour adopts the parent layer-0 target; else it
    /// uses its own resolved colour / layer.
    fn chain_mesh_inherit(
        &self,
        ins: &document::entities::Insert,
        parent: &BlockMeshInherit,
    ) -> BlockMeshInherit {
        use document::types::Color;
        let bg = self.current_bg();
        let shown = |color| crate::scene::view::render::adapt_to_bg(color, bg);
        let on_l0 = crate::scene::view::render::is_effective_layer_zero(&ins.common.layer);
        let insert_entity = EntityType::Insert(Box::new(ins.clone()));
        let has_book_color =
            crate::scene::view::render::has_resolved_book_color(&self.session.document, &insert_entity);
        let child_ins_color = if !has_book_color && ins.common.color == Color::ByBlock {
            parent.insert_color
        } else if !has_book_color && on_l0 && ins.common.color == Color::ByLayer {
            parent.layer0_color
        } else {
            crate::scene::view::render::render_style_for(&self.session.document, &insert_entity).0
        };
        let child_l0 = if on_l0 {
            parent.layer0_color
        } else {
            crate::scene::view::render::layer_render_style(&self.session.document, &ins.common.layer)
                .color
        };
        let child_insert_material = if ins.common.material_flags == 1 {
            parent.insert_material.clone()
        } else if on_l0 && ins.common.material_flags == 0 {
            parent.layer0_material.clone()
        } else {
            crate::scene::model::material_model::resolve_material_with_base(
                &self.session.document,
                &insert_entity,
                shown(child_ins_color),
                Some(&parent.insert_material),
                self.models.material_base_dir.as_deref(),
            )
        };
        let child_l0_material = if on_l0 {
            parent.layer0_material.clone()
        } else {
            crate::scene::model::material_model::resolve_layer_material_with_base(
                &self.session.document,
                &ins.common.layer,
                shown(child_l0),
                self.models.material_base_dir.as_deref(),
            )
        };
        BlockMeshInherit {
            insert_color: child_ins_color,
            layer0_color: child_l0,
            insert_material: child_insert_material,
            layer0_material: child_l0_material,
        }
    }

    /// Per-instance colour override for a block-internal solid mesh: ByBlock →
    /// insert colour, layer-0 + ByLayer → insert-layer colour, a colour the
    /// background turned → that colour, else `None` (keep the cached one). Applies the same REFEDIT fade as
    /// `recolor_meshes`, keyed on the inner solid handle. (#221)
    fn block_mesh_override_color(
        &self,
        e: &EntityType,
        h: Handle,
        inherit: Option<&BlockMeshInherit>,
        own_alpha: f32,
    ) -> Option<[f32; 4]> {
        let inherit = inherit?;
        use document::types::Color;
        let common = e.common();
        let on_l0 = crate::scene::view::render::is_effective_layer_zero(&common.layer);
        let has_book_color = crate::scene::view::render::has_resolved_book_color(&self.session.document, e);
        let mut c = if !has_book_color && common.color == Color::ByBlock {
            inherit.insert_color
        } else if !has_book_color && on_l0 && common.color == Color::ByLayer {
            // Inherit the insert layer's RGB but keep the solid's own alpha,
            // matching the wire/hatch path (render_style_for_block_sub).
            [
                inherit.layer0_color[0],
                inherit.layer0_color[1],
                inherit.layer0_color[2],
                own_alpha,
            ]
        } else {
            // Its own colour is on the mesh already, turned black or white
            // where that contrasts with the background: the faces take the
            // colour itself back (#6388).
            let own = crate::scene::view::render::render_style_for(&self.session.document, e).0;
            if crate::scene::view::render::adapt_to_bg(own, self.current_bg()) == own {
                return None;
            }
            [own[0], own[1], own[2], own_alpha]
        };
        if let Some(keep) = &self.session.visibility.refedit_keep {
            if !keep.contains(&h) {
                c = crate::scene::cache::block_cache::refedit_fade(c, self.current_bg(), self.display_settings.display_options);
            }
        }
        Some(c)
    }

    fn block_mesh_override_material(
        &self,
        entity: &EntityType,
        inherit: Option<&BlockMeshInherit>,
    ) -> Option<crate::scene::model::material_model::MeshMaterial> {
        let inherit = inherit?;
        let common = entity.common();
        if common.material_flags == 1 {
            Some(inherit.insert_material.clone())
        } else if common.material_flags == 0
            && crate::scene::view::render::is_effective_layer_zero(&common.layer)
        {
            Some(inherit.layer0_material.clone())
        } else {
            None
        }
    }

    /// Each object drawn in the current space that `keep` accepts, once, as a
    /// `(handle, entity)` clone for a modify command's working copy. Only the
    /// resident wire names are read and block copies stay unexpanded: one
    /// object can own many wires, and cloning per expanded wire copied a large
    /// drawing many times over when the command started (#1978).
    pub fn visible_entities_for_edit(
        &self,
        keep: impl Fn(&EntityType) -> bool + Sync,
    ) -> Vec<(Handle, EntityType)> {
        use crate::par::prelude::*;
        // The set picks read in this space (the active viewport's model
        // wires in MSPACE): on a sheet the drawn composite projects every
        // viewport's model content, seconds and gigabytes for a handle list.
        let wires = self.whole_hit_test_wires();
        let mut seen: HashSet<Handle> = HashSet::default();
        let handles: Vec<Handle> = wires
            .handles()
            .filter(|handle| seen.insert(*handle))
            .collect();
        // Cloned side by side: TRIM, OFFSET and the like copy every drawn
        // object of a large drawing when they start.
        let document = &self.session.document;
        handles
            .par_iter()
            .filter_map(|&handle| {
                let entity = document.get_entity(handle).filter(|e| keep(e))?;
                Some((handle, entity.clone()))
            })
            .collect()
    }

    /// Only the handles of editable, visible HATCH entities. Modification
    /// commands need these in addition to the wire-based entity list: hatch
    /// fills are rendered separately and otherwise never reach TRIM.
    /// Unlike visible_hatches_for_click this never clones GPU hatch models.
    pub fn visible_hatch_handles_for_edit(&self) -> Vec<Handle> {
        let interactive = self.hatch_interaction_filter();
        self.models.hatches
            .keys()
            .copied()
            .filter(|handle| {
                interactive(*handle)
                    && matches!(
                        self.session.document.get_entity(*handle),
                        Some(EntityType::Hatch(_))
                    )
                    && !self.session.is_reference_only(*handle)
            })
            .collect()
    }

    /// The hatch of `owner` drawn on top at `point`, seen from above: inside
    /// its boundary and, for a pattern, within `tolerance` of a stroke.
    pub fn fill_at_point_xy(&self, owner: Handle, point: glam::DVec2, tolerance: f64) -> Option<Handle> {
        let depths = self.draw_depth_map();
        let depth = |handle: &Handle| depths.get(&handle.value()).copied().unwrap_or([0.0; 2]);
        self.visible_hatches_for_click(None)
            .into_iter()
            .filter(|(handle, hatch)| {
                let owned = self
                    .session.document
                    .get_entity(*handle)
                    .is_some_and(|entity| {
                        matches!(entity, EntityType::Hatch(_)) && entity.common().owner_handle == owner
                    });
                if !owned {
                    return false;
                }
                let ring: Vec<iced::Point> = hatch
                    .world_outline()
                    .into_iter()
                    .map(|[x, y, _]| iced::Point::new(x as f32, y as f32))
                    .collect();
                let local = iced::Point::new(
                    (point.x - hatch.world_origin[0]) as f32,
                    (point.y - hatch.world_origin[1]) as f32,
                );
                ring.len() >= 3
                    && pick::hit_test::point_in_polygon(local, &ring)
                    && (!hatch.lies_level()
                        || hatch
                            .pattern_distance([point.x, point.y])
                            .is_none_or(|distance| distance <= tolerance))
            })
            .map(|(handle, _)| handle)
            .max_by(|a, b| {
                let (da, db) = (depth(a), depth(b));
                da[0]
                    .total_cmp(&db[0])
                    .then(da[1].total_cmp(&db[1]))
                    .then(a.value().cmp(&b.value()))
            })
    }

    /// Hatches eligible for click / box / lasso hit-testing in the current
    /// layout. Filters out block-internal source hatches (stored in
    /// `self.models.hatches` at block-local coords for the block-defn position,
    /// which doesn't project correctly through the offset-rel view_proj
    /// and was causing the wrong hatch to be selected on click).
    pub fn visible_hatches_for_click(
        &self,
        candidate_handles: Option<&HashSet<Handle>>,
    ) -> HashMap<Handle, HatchModel> {
        let interactive = self.hatch_interaction_filter();
        // A fill on the sheet is picked where the sheet draws it.
        let drawn = self.sheet_drawn_hatch_model();
        let visible = |h: Handle, m: &HatchModel| {
            interactive(h).then(|| (h, drawn(h, m).unwrap_or_else(|| m.clone())))
        };
        if let Some(handles) = candidate_handles {
            handles
                .iter()
                .filter_map(|&handle| {
                    self.models.hatches
                        .get(&handle)
                        .and_then(|hatch| visible(handle, hatch))
                })
                .collect()
        } else {
            self.models.hatches
                .iter()
                .filter_map(|(&handle, hatch)| visible(handle, hatch))
                .collect()
        }
    }

    /// Whether a fill takes part in picking. The layout block and annotation
    /// state each search the document's objects, so they are resolved once
    /// per filter, not once per fill (#2023).
    fn hatch_interaction_filter(&self) -> impl Fn(Handle) -> bool + '_ {
        let scale = self.displayed_annotation_scale_handle();
        let all_visible = self.annotation_all_visible();
        let block = self.interaction_block_handle();
        move |handle| {
            let Some(entity) = self.session.document.get_entity(handle) else {
                return false;
            };
            // Use the SOLID's WCS-aware wire fill for interaction as well as
            // drawing. Its cached HatchModel is flattened to XY for plotting
            // and must not leave an invisible selection target at z=0 (#617).
            if matches!(entity, EntityType::Solid(_)) {
                return false;
            }
            let common = entity.common();
            // First: most fills of a drawing with references sit in blocks.
            self.belongs_to_visible_block(handle, common.owner_handle, block)
                && !self.display_entity_invisible(common)
                && !self.entity_temporarily_hidden(handle)
                && !self.entity_layer_hidden(handle, &common.layer)
                && !self.entity_interaction_layer_frozen(handle, &common.layer)
                && !crate::scene::annotative::annotative_offscale_for(
                    &self.session.document,
                    common,
                    scale,
                    all_visible,
                )
        }
    }

    /// The fill the sheet draws for a hatch on it: the representation of the
    /// scale the sheet stores, rebuilt as `paper_canvas_hatches` does, while
    /// the cache holds the displayed scale's. `None` where the cached fill is
    /// the drawn one. The sheet and its scale are resolved once per call.
    fn sheet_drawn_hatch_model(&self) -> impl Fn(Handle, &HatchModel) -> Option<HatchModel> + '_ {
        let sheet = self
            .current_sheet_block_handle()
            .map(|block| (block, self.session.paper_annotation_scale_handle()));
        move |handle: Handle, model: &HatchModel| {
            let (block, scale) = sheet?;
            let entity = self.session.document.get_entity(handle)?;
            if !matches!(entity, EntityType::Hatch(_))
                || !self.belongs_to_visible_block(handle, entity.common().owner_handle, block)
            {
                return None;
            }
            // Only an object with representations draws another fill.
            crate::scene::annotative::active_object_context_for_scale(
                &self.session.document,
                handle,
                scale,
            )?;
            let contextual = crate::scene::annotative::entity_for_annotation_context(
                &self.session.document,
                entity,
                scale,
            );
            let EntityType::Hatch(dxf) = contextual.as_ref() else {
                return None;
            };
            let mut drawn = Self::hatch_model_from_dxf(dxf, model.color)?;
            drawn.entity = model.entity;
            Some(drawn)
        }
    }

    fn hatch_pick_sources(&self) -> Option<Arc<render_graph::HatchSources>> {
        let document = &self.session.document;
        if document.entity_count() < 65_536 || Self::low_memory_viewing() {
            return None;
        }
        let mut cache = self.caches.hatch_sources.borrow_mut();
        let epoch = self.epochs.geometry_epoch;
        if let Some((stamp, sources)) = cache.as_mut() {
            if *stamp == epoch || self.view_masks_only_since(*stamp) {
                *stamp = epoch;
                return sources.clone();
            }
        }
        let sources = render_graph::HatchSources::build(document).map(Arc::new);
        *cache = Some((epoch, sources.clone()));
        sources
    }

    /// Instanced hatch models keyed by their block-backed host handle.
    pub fn insert_hatches_for_click(&self) -> Arc<HashMap<Handle, Vec<HatchModel>>> {
        let interaction_block = self.interaction_block_handle();
        let space_key = self.interaction_fill_space_key();
        {
            let c = self.caches.insert_hatch_cache.borrow();
            if let Some(&(epoch, _, ref arc)) = c.iter().find(|(_, space, _)| *space == space_key) {
                if self.category_cache_valid(epoch, CACHE_CATEGORY_INSERT_HATCH, |handle| {
                        self.session.document.get_entity(handle).is_some_and(|entity| {
                            render_graph::entity_render_block_uses(
                                &self.session.document,
                                entity,
                                self.display_settings.annotation_scale,
                            )
                            .into_iter()
                            .any(|block_use| block_use.active)
                        })
                    })
                {
                    let arc = Arc::clone(arc);
                    drop(c);
                    if let Some((cached_epoch, _, _)) = self
                        .caches
                        .insert_hatch_cache
                        .borrow_mut()
                        .iter_mut()
                        .find(|(_, space, _)| *space == space_key)
                    {
                        *cached_epoch = self.epochs.geometry_epoch;
                    }
                    return arc;
                }
            }
        }
        // Only some entities changed since the cached map was built (no
        // structural delta in between): rebuild the entries of those
        // entities alone. A paste of many INSERTs otherwise paid a walk of
        // every block reference in the drawing on the first click after it.
        let stale = {
            let mut cache = self.caches.insert_hatch_cache.borrow_mut();
            cache
                .iter()
                .position(|(_, space, _)| *space == space_key)
                .map(|position| cache.remove(position))
        };
        if let Some((epoch, cached_space, mut map)) = stale {
            if cached_space == space_key && self.draw_depths_kept_since(epoch) {
                if let Some(changes) = self.replay_since(epoch) {
                    let changed: Vec<Handle> = changes.iter().map(|(handle, _)| *handle).collect();
                    let fresh = self.collect_insert_hatches(
                        interaction_block,
                        None,
                        changed
                            .iter()
                            .filter_map(|handle| self.session.document.get_entity(*handle)),
                    );
                    let entries = Arc::make_mut(&mut map);
                    for handle in &changed {
                        entries.remove(handle);
                    }
                    entries.extend(fresh);
                    keep_by_space(
                        &mut self.caches.insert_hatch_cache.borrow_mut(),
                        (self.epochs.geometry_epoch, space_key, Arc::clone(&map)),
                    );
                    return map;
                }
            }
        }
        if crate::perf::enabled() {
            let cache = self.caches.insert_hatch_cache.borrow();
            crate::perf_record!(
                "[perf] insert-hatches rebuild space={space_key:x} held={:?} epoch={}",
                cache.iter().map(|(epoch, space, _)| (*epoch, format!("{space:x}"))).collect::<Vec<_>>(),
                self.epochs.geometry_epoch
            );
        }
        let document = &self.session.document;
        let arc = Arc::new(if let Some(sources) = self.hatch_pick_sources() {
            if sources.is_empty() {
                HashMap::default()
            } else {
                self.collect_insert_hatches(
                    interaction_block,
                    Some(&sources),
                    sources.hosts(document, interaction_block),
                )
            }
        } else {
            self.collect_insert_hatches(interaction_block, None, document.entities())
        });
        keep_by_space(
            &mut self.caches.insert_hatch_cache.borrow_mut(),
            (self.epochs.geometry_epoch, space_key, Arc::clone(&arc)),
        );
        arc
    }

    /// Hatches inside the block references among `entities`, placed in
    /// world space, keyed by the reference that draws them.
    fn collect_insert_hatches<'a>(
        &'a self,
        interaction_block: Handle,
        sources: Option<&render_graph::HatchSources>,
        entities: impl Iterator<Item = &'a EntityType>,
    ) -> HashMap<Handle, Vec<HatchModel>> {
        // No block definition holds a hatch, so no reference places one.
        if sources.is_none()
            && !render_graph::any_block_definition_holds(&self.session.document, |entity| {
                matches!(entity, EntityType::Hatch(_))
            })
        {
            return HashMap::default();
        }
        // Skip block subtrees that contain no hatch at all. The presence test
        // is memoised across instances.
        let mut hatch_memo: std::collections::HashMap<String, bool> =
            std::collections::HashMap::new();
        // Fills placed as the space worked in draws them: the sheet at the
        // scale it stores, whatever viewport is picked.
        let annotation_scale_handle = self.interaction_annotation_scale_handle();
        let all_visible = self.annotation_all_visible();
        let depth_map = self.draw_depth_map();
        let frozen: HashSet<Handle> = self
            .interaction_viewport_frozen_layers()
            .into_iter()
            .flatten()
            .copied()
            .collect();
        let visibility_reveal = self.visibility_reveal_handles();
        let graph = render_graph::RenderSceneGraph::new(
            &self.session.document,
            (!frozen.is_empty()).then_some(&frozen),
            annotation_scale_handle,
            all_visible,
            depth_map.as_ref(),
        )
        .with_refedit_placements(&self.caches.refedit_placements)
        .with_visibility_reveal(&visibility_reveal)
        .with_revealed(Some(&self.session.visibility.revealed))
        .for_hatch_picking(sources)
        // The cache is keyed on `interaction_space_key`, already walk-folded,
        // so this build always serves the walked interaction space.
        .with_layer_walk(self.interaction_layer_walk())
        .with_annotation_scale(self.display_settings.annotation_scale);
        // As in the drawing: a layer that is off leaves the members of a
        // reference that show on other layers.
        let layer_hides_reference = |host: &EntityType| {
            let common = host.common();
            let record = self.session.document.layers.get(&common.layer);
            !self.session.is_revealed(common.handle)
                && (self.layer_walk_hidden(record)
                    || record.is_some_and(|layer| {
                        render_graph::layer_hides_entity(&self.session.document, host, layer)
                    }))
        };
        let mut hosts = Vec::new();
        for entity in entities {
            // Most objects of a drawing with references sit in their blocks.
            let owner = entity.common().owner_handle;
            if !owner.is_null() && !interaction_block.is_null() && owner != interaction_block {
                continue;
            }
            let contextual = crate::scene::annotative::entity_for_annotation_context(
                &self.session.document,
                entity,
                annotation_scale_handle,
            );
            let host = contextual.as_ref();
            let common = host.common();
            // Cheap, memoised filter first: most entities use no block that
            // holds a hatch, and the visibility tests below are far costlier
            // per entity than this lookup.
            let block_uses: Vec<_> =
                render_graph::entity_render_block_uses(&self.session.document, host, self.display_settings.annotation_scale)
                    .into_iter()
                    .filter(|block_use| {
                        block_use.active
                            && render_graph::block_contains_hatch(
                                &self.session.document,
                                &block_use.insert.block_name,
                                &mut hatch_memo,
                            )
                    })
                    .collect();
            if block_uses.is_empty() {
                continue;
            }
            if self.display_entity_invisible(common)
                || self.entity_temporarily_hidden(common.handle)
                || layer_hides_reference(host)
                || self.entity_interaction_layer_frozen(common.handle, &common.layer)
                || crate::scene::annotative::annotative_offscale_for(
                    &self.session.document,
                    common,
                    annotation_scale_handle,
                    all_visible,
                )
            {
                continue;
            }
            if !self.belongs_to_visible_block(common.handle, common.owner_handle, interaction_block)
            {
                continue;
            }
            let revealed = self.session.is_revealed(common.handle);
            hosts.push((common.handle, revealed, block_uses));
        }
        let document = &self.session.document;
        let layer_walk = self.interaction_layer_walk();
        let bg = self.current_bg();
        // Only members that place a block ask for the lock.
        let hatch_memo = std::sync::Mutex::new(hatch_memo);
        let holds_hatch = |member: &EntityType| {
            render_graph::entity_render_block_uses(document, member, 1.0).iter().any(|block_use| {
                block_use.active
                    && hatch_memo.lock().is_ok_and(|mut memo| {
                        render_graph::block_contains_hatch(document, &block_use.insert.block_name, &mut memo)
                    })
            })
        };
        // One reference can place a whole site plan, and the first hover in
        // a viewport waits for all of them (#5862).
        use crate::par::prelude::*;
        let placed: Vec<(Handle, Vec<HatchModel>)> = hosts
            .par_iter()
            .map(|(handle, revealed, block_uses)| {
                let mut fills = Vec::new();
                for block_use in block_uses {
                    graph.walk_block_use(
                        block_use,
                        *handle,
                        |entity, _| {
                            matches!(entity, EntityType::Hatch(_)) || holds_hatch(entity)
                        },
                        |entity, context| {
                            let EntityType::Hatch(source) = entity else {
                                return;
                            };
                            let layer = context.effective_layer(&source.common.layer);
                            if !revealed && layer_hidden_in(document, layer_walk, &layer) {
                                return;
                            }
                            let mut hatch = source.clone();
                            crate::entities::hatch::place_hatch(&mut hatch, &context.transform);
                            let color = crate::scene::view::render::adapt_to_bg(
                                context.style_for(document, entity).0,
                                bg,
                            );
                            let Some(mut model) = Self::hatch_model_from_dxf(&hatch, color) else {
                                return;
                            };
                            model.effective_layer = Some(Arc::from(layer));
                            let (clips, turned) = (&context.clips, &context.turned_clips);
                            if pick::xclip::clip_hatch(&mut model, clips, turned) {
                                fills.push(model);
                            }
                        },
                    );
                }
                (*handle, fills)
            })
            .collect();
        placed.into_iter().filter(|(_, fills)| !fills.is_empty()).collect()
    }

    /// Wires that should participate in hit-testing, snapping, and selection.
    ///
    /// - Model layout: the active model window when available, otherwise the
    ///   full model. World-coordinate queries request their own source.
    /// - PSPACE (paper layout, no active viewport): paper-space entities only —
    ///   viewport content is NOT interactive.
    /// - MSPACE (active viewport set): model-space content of the active viewport
    ///   only — paper-space entities are NOT interactive.
    pub fn hit_test_wires(&self) -> WireSet {
        if self.session.current_layout == "Model" {
            // Callers can hold the selection borrow (a click inside a
            // gesture); the whole model then answers the hit test.
            let size = Self::low_memory_viewing()
                .then(|| self.selection.try_borrow().ok().map(|s| s.view.vp_size))
                .flatten();
            if let Some((width, height)) = size {
                let camera = self.view_state.camera.borrow().clone();
                if let Some(wires) = self.bounded_model_wires(&camera, width / height) {
                    return wires.into();
                }
            }
        }
        self.whole_hit_test_wires()
    }

    pub fn whole_hit_test_wires(&self) -> WireSet {
        if self.session.current_layout == "Model" {
            return self.wires_seen_by(self.entity_wires_arc(), &self.navigation_camera(), None);
        }
        match self.session.active_viewport {
            None => self.paper_sheet_wires_arc(),
            // MSPACE editing already uses the viewport's model camera, so its
            // interaction source must stay in model coordinates too. The old
            // projected-Paper copy rebuilt a large Vec/Arc and interaction
            // index on entry even though the resident model set already exists.
            Some(vp_handle) => {
                let wires = self.model_wires_for_viewport_arc(vp_handle, 0.0);
                self.wires_seen_by(wires, &self.navigation_camera(), Some(vp_handle))
            }
        }
    }

    /// Wires of the space being edited that may cross a world-XY box: the
    /// indexed broad phase in model space, every wire elsewhere.
    pub fn interaction_candidates_xy(
        &self,
        aabb: [f64; 4],
    ) -> crate::scene::pick::interaction_index::InteractionCandidates {
        let WireSet { wires, points } = self.whole_hit_test_wires();
        let candidates = if self.session.current_layout != "Model"
            || !self.interaction_index_worthwhile(&wires)
        {
            self.materialize_stubs_cached(
                crate::scene::pick::interaction_index::InteractionCandidates::all(wires),
            )
        } else {
            self.indexed_interaction_candidates_xy(wires, aabb, false, false, false, None)
        };
        self.without_hidden_clouds(candidates)
            .with_points(points.wires_in(&aabb, points.stored_reach()))
    }

    /// Small simple sets are cheaper to scan. Either many wires or substantial
    /// sub-geometry (one giant polyline/text batch/mesh) enables the index.
    const INTERACTION_INDEX_MIN_WIRES: usize = 4_000;
    const INTERACTION_INDEX_MIN_WORK: usize = 20_000;

    /// `InteractionCandidates::materialize_stubs`, but an unrestricted
    /// expansion of a wire set already expanded under this `geometry_epoch`
    /// is reused instead of recomputed. A restricted (XY- or index-limited)
    /// query depends on the query too, so it is passed straight through.
    fn materialize_stubs_cached(
        &self,
        candidates: crate::scene::pick::interaction_index::InteractionCandidates,
    ) -> crate::scene::pick::interaction_index::InteractionCandidates {
        if !candidates.expansion_is_unrestricted() {
            return candidates.materialize_stubs();
        }
        let Some(source) = candidates.snapshot_arc() else {
            return candidates.materialize_stubs();
        };
        if !candidates.has_stubs() {
            return candidates;
        }
        // Which guard rejected the entry, so the cost of a miss can be
        // attributed: `geometry` moves on any entity edit, `block` only when a
        // definition changes, and the expansion depends on the latter.
        let mut miss = "no-entry";
        if let Some((weak, epoch, block_epoch, wires)) = self.caches.stub_expansion_cache.borrow().as_ref()
        {
            let same_source = weak
                .upgrade()
                .is_some_and(|alive| Arc::ptr_eq(&alive, &source));
            let same_geometry = *epoch == self.epochs.geometry_epoch;
            let same_block = *block_epoch == self.epochs.block_epoch;
            if same_geometry && same_source {
                if crate::perf::enabled() {
                    crate::perf_record!(
                        "[perf] stub-cache hit wires={} source={}",
                        wires.len(),
                        source.len(),
                    );
                }
                return candidates.with_materialized(Arc::clone(wires));
            }
            miss = match (same_source, same_geometry, same_block) {
                (false, _, _) => "source",
                (true, false, true) => "geometry-only",
                (true, false, false) => "geometry-and-block",
                (true, true, _) => "unreachable",
            };
        }
        if crate::perf::enabled() {
            crate::perf_record!("[perf] stub-cache miss reason={}", miss);
        }
        let expanded = candidates.materialize_stubs();
        if let Some(wires) = expanded.snapshot_arc() {
            let budget = if Self::low_memory_viewing() { 16 } else { 64 } << 20;
            let mut cache = self.caches.stub_expansion_cache.borrow_mut();
            if wires.len() * std::mem::size_of::<WireModel>() > budget
                || Self::resident_wire_bytes(&wires) > budget
            {
                *cache = None;
                return expanded;
            }
            *cache = Some((
                Arc::downgrade(&source),
                self.epochs.geometry_epoch,
                self.epochs.block_epoch,
                wires,
            ));
        }
        expanded
    }

    fn interaction_index_worthwhile(&self, wires: &[WireModel]) -> bool {
        wires.len() >= Self::INTERACTION_INDEX_MIN_WIRES
            || crate::scene::pick::interaction_index::InteractionIndex::estimated_work(wires)
                >= Self::INTERACTION_INDEX_MIN_WORK
            // A slot can stand for a whole block. Keep aperture queries
            // indexed even when the number of resident slots is small.
            || wires.iter().any(|wire| wire.stub().is_some())
            || self.models.hatches.len() >= Self::INTERACTION_INDEX_MIN_WIRES
            || self.models.meshes.len().saturating_add(self.models.block_meshes.len())
                >= Self::INTERACTION_INDEX_MIN_WIRES
            || self
                .models.hatches
                .values()
                .any(|hatch| hatch.boundary.len() >= Self::INTERACTION_INDEX_MIN_WORK)
            || self
                .models.meshes
                .values()
                .chain(self.models.block_meshes.values())
                .any(|set| {
                    set.lods
                        .first()
                        .is_some_and(|mesh| mesh.verts.len() >= Self::INTERACTION_INDEX_MIN_WORK)
                })
    }

    pub fn view_needs_projected_interaction(&self) -> bool {
        let camera = self.navigation_camera();
        let (width, height) = self.selection.try_borrow().ok()
            .map(|selection| selection.view.vp_size)
            .unwrap_or((1.0, 1.0));
        let matrix = camera.view_proj_rte(iced::Rectangle {
            x: 0.0, y: 0.0, width: width.max(1.0), height: height.max(1.0),
        });
        camera.projection == view::camera::Projection::Perspective
            || (camera.rotation * glam::Vec3::Z).truncate().length_squared() > 1.0e-12
            || matrix.z_axis.x.abs() >= 1e-9
            || matrix.z_axis.y.abs() >= 1e-9
            || (matrix.w_axis.w - 1.0).abs() >= 1e-6
    }

    /// [`Self::view_needs_projected_interaction`], or a sheet holding a
    /// tilted or perspective viewport: picking through it, once entered, asks
    /// the same index in projection, so that part is built with the index
    /// instead of on the first hover there (~350 ms).
    pub fn interaction_may_need_projection(&self) -> bool {
        if self.view_needs_projected_interaction() {
            return true;
        }
        if self.session.current_layout == "Model" {
            return false;
        }
        let document = &self.session.document;
        self.layout_content_viewports().iter().any(|&handle| {
            matches!(
                document.get_entity(handle),
                Some(EntityType::Viewport(viewport))
                    if viewport.status.perspective
                        || viewport.view_direction.x.abs() > 1e-9
                        || viewport.view_direction.y.abs() > 1e-9
            )
        })
    }

    /// A projected pick of `wires` would build its index's broad phases on
    /// this thread first: start them on a worker instead and say so, so the
    /// caller picks once they are there. `false` on the web, which has no
    /// worker to build them on and builds them on the pick as before.
    pub fn projected_pick_pending(&self, wires: &Arc<Vec<WireModel>>) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !self.view_needs_projected_interaction() {
                return false;
            }
            let index = self.full_space_interaction_overlay(wires)
                .map(|(_, base, _)| base)
                .or_else(|| self.cached_interaction_index(wires));
            match index {
                Some(index) if !index.screen_ready() => {
                    index.prepare_screen_in_background();
                    true
                }
                _ => false,
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = wires;
            false
        }
    }

    /// Navigation can start building a projected index before the first pick.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn prepare_projected_interaction(&self) {
        if !self.view_needs_projected_interaction() {
            return;
        }
        let cache = self.caches.interaction_index_cache.borrow();
        if let Some((_, _, _, index)) = cache.iter().rev().find(|(epoch, _, source, _)| {
            *epoch == self.epochs.geometry_epoch && source.strong_count() > 0
        }) {
            index.prepare_screen_in_background();
        }
    }

    fn cached_interaction_index(
        &self,
        wires: &Arc<Vec<WireModel>>,
    ) -> Option<Arc<crate::scene::pick::interaction_index::InteractionIndex>> {
        let source = Arc::as_ptr(wires) as usize;
        let mut cache = self.caches.interaction_index_cache.borrow_mut();
        cache
            .retain(|(epoch, _, weak, _)| *epoch == self.epochs.geometry_epoch && weak.strong_count() > 0);
        if let Some(position) = cache.iter().position(|(_, ptr, weak, _)| {
            *ptr == source
                && weak
                    .upgrade()
                    .is_some_and(|cached| Arc::ptr_eq(&cached, wires))
        }) {
            let entry = cache.remove(position);
            let index = Arc::clone(&entry.3);
            cache.push(entry);
            if self.session.current_layout == "Model" && !self.is_bounded_model_source(wires) {
                *self.caches.interaction_base_index_cache.borrow_mut() = Some((
                    self.epochs.geometry_epoch,
                    self.interaction_space_key(),
                    Arc::clone(&index),
                ));
            }
            return Some(index);
        }
        None
    }

    fn cache_interaction_index(
        &self,
        epoch: u64,
        wires: Arc<Vec<WireModel>>,
        index: Arc<crate::scene::pick::interaction_index::InteractionIndex>,
    ) {
        const MAX_CACHED_SOURCES: usize = 4;
        #[cfg(not(target_arch = "wasm32"))]
        if self.interaction_may_need_projection() {
            index.prepare_screen_in_background();
        }
        let source = Arc::as_ptr(&wires) as usize;
        let mut cache = self.caches.interaction_index_cache.borrow_mut();
        cache.retain(|(cached_epoch, ptr, weak, _)| {
            *cached_epoch == self.epochs.geometry_epoch
                && weak.strong_count() > 0
                && !(*cached_epoch == epoch && *ptr == source)
        });
        cache.push((epoch, source, Arc::downgrade(&wires), Arc::clone(&index)));
        if cache.len() > 1 {
            let budget = self.optional_interaction_cache_budget();
            let mut bytes: usize = cache.iter().map(|(_, _, _, index)| index.estimated_bytes()).sum();
            while cache.len() > MAX_CACHED_SOURCES || (cache.len() > 1 && bytes > budget) {
                let (_, _, _, evicted) = cache.remove(0);
                bytes = bytes.saturating_sub(evicted.estimated_bytes());
            }
        }
        if epoch == self.epochs.geometry_epoch
            && self.session.current_layout == "Model"
            && !self.is_bounded_model_source(&wires)
        {
            *self.caches.interaction_base_index_cache.borrow_mut() =
                Some((epoch, self.interaction_space_key(), index));
            self.caches.interaction_overlay_index_cache.borrow_mut().take();
        }
    }

    /// Return a stable build key when this source needs its large
    /// interaction index. The app uses it to deduplicate background builds.
    pub fn interaction_index_build_key(
        &self,
        wires: &Arc<Vec<WireModel>>,
        screen_height_px: f32,
    ) -> Option<(u64, usize)> {
        let key = (self.epochs.geometry_epoch, Arc::as_ptr(wires) as usize);
        if !self.interaction_source_is_resident(wires, screen_height_px.max(1.0))
            || !self.interaction_index_worthwhile(wires)
            || (!self.is_bounded_model_source(wires)
                && self.interaction_overlay_base().is_some_and(|(base_epoch, _, changes)| {
                    changes.len() < Self::INTERACTION_OVERLAY_REFRESH_HANDLES
                        && self.tessellation.geometry_deltas.borrow().iter().rev()
                            .take_while(|delta| delta.epoch > base_epoch)
                            .take(Self::INTERACTION_OVERLAY_REFRESH_HANDLES).count()
                            < Self::INTERACTION_OVERLAY_REFRESH_HANDLES
                }))
        {
            return None;
        }
        if self.cached_interaction_index(wires).is_some() {
            if self.tessellation.interaction_index_pending_key.get() == Some(key) {
                self.tessellation.interaction_index_pending_key.set(None);
            }
            return None;
        }
        Some(key)
    }

    pub fn mark_interaction_index_pending(&self, epoch: u64, source: usize) {
        self.tessellation.interaction_index_pending_key
            .set(Some((epoch, source)));
    }

    pub fn interaction_base_space_for(&self, wires: &Arc<Vec<WireModel>>) -> Option<u64> {
        (self.session.current_layout == "Model" && self.is_resident_wire_set(wires))
            .then(|| self.interaction_space_key())
    }

    /// Install a fully prepared background index only if its geometry/source
    /// still belongs to this scene.
    pub fn install_prepared_interaction_index(
        &self,
        epoch: u64,
        source: usize,
        wires: std::sync::Weak<Vec<WireModel>>,
        index: Arc<crate::scene::pick::interaction_index::InteractionIndex>,
    ) -> bool {
        self.install_prepared_interaction_index_for_space(epoch, source, wires, index, None)
    }

    /// A background snapshot may still become the base for the same model
    /// space when every intervening edit can be replayed by the overlay.
    pub fn install_prepared_interaction_index_for_space(
        &self,
        epoch: u64,
        source: usize,
        wires: std::sync::Weak<Vec<WireModel>>,
        index: impl Into<Option<Arc<crate::scene::pick::interaction_index::InteractionIndex>>>,
        model_space: Option<u64>,
    ) -> bool {
        if self.tessellation.interaction_index_pending_key.get() == Some((epoch, source)) {
            self.tessellation.interaction_index_pending_key.set(None);
        }
        let Some(index) = index.into() else {
            return false;
        };
        if epoch < self.epochs.geometry_epoch {
            // Interactive edits can continue while the index is built. The
            // journal tombstones and replaces any keys touched since this snapshot.
            if let Some(space) = model_space {
                let mut base = self.caches.interaction_base_index_cache.borrow_mut();
                if self.session.current_layout == "Model"
                    && space == self.interaction_space_key()
                    && base.as_ref().is_none_or(|(existing, _, _)| *existing < epoch)
                    && self.replay_interaction_changes_since(epoch)
                        .is_some_and(|changes| changes.len() <= Self::INTERACTION_OVERLAY_MAX_HANDLES)
                {
                    *base = Some((epoch, space, index));
                    self.caches.interaction_overlay_index_cache.borrow_mut().take();
                    return true;
                }
            }
            return false;
        }
        let Some(wires) = wires.upgrade() else {
            return false;
        };
        if epoch != self.epochs.geometry_epoch
            || Arc::as_ptr(&wires) as usize != source
            || (self.session.current_layout == "Model"
                && !self.is_bounded_model_source(&wires)
                && !self.is_resident_wire_set(&wires))
        {
            return false;
        }
        self.cache_interaction_index(epoch, wires, index);
        true
    }

    // Refresh in the background before a long edit session accumulates a large
    // delta or a long polyline command exhausts the geometry journal.
    const INTERACTION_OVERLAY_REFRESH_HANDLES: usize = 128;
    const INTERACTION_OVERLAY_MAX_HANDLES: usize = 2_048;

    fn full_space_interaction_overlay(&self, wires: &Arc<Vec<WireModel>>) -> Option<OverlayBase> {
        if self.is_bounded_model_source(wires) {
            return None;
        }
        self.interaction_overlay_base()
    }

    fn interaction_overlay_base(&self) -> Option<OverlayBase> {
        let space_key = self.interaction_space_key();
        let (epoch, index) = {
            let cache = self.caches.interaction_base_index_cache.borrow();
            let (epoch, cached_space, index) = cache.as_ref()?;
            if *epoch == self.epochs.geometry_epoch || *cached_space != space_key {
                return None;
            }
            (*epoch, Arc::clone(index))
        };
        {
            let cached = self.tessellation.interaction_overlay_changes.borrow();
            if let Some((base_epoch, geometry_epoch, cached_space, changes)) = cached.as_ref() {
                if *base_epoch == epoch
                    && *geometry_epoch == self.epochs.geometry_epoch
                    && *cached_space == space_key
                {
                    return (changes.len() <= Self::INTERACTION_OVERLAY_MAX_HANDLES)
                        .then_some((epoch, index, Arc::clone(changes)));
                }
            }
        }
        let changes = Arc::new(self.replay_interaction_changes_since(epoch)?);
        *self.tessellation.interaction_overlay_changes.borrow_mut() =
            Some((epoch, self.epochs.geometry_epoch, space_key, Arc::clone(&changes)));
        (changes.len() <= Self::INTERACTION_OVERLAY_MAX_HANDLES)
            .then_some((epoch, index, changes))
    }

    fn interaction_overlay_changed_index(
        &self,
        base_epoch: u64,
        changes: &[(Handle, ChangeKind)],
        resident: Option<&Arc<Vec<WireModel>>>,
    ) -> Arc<InteractionOverlayIndex> {
        let space = self.interaction_space_key();
        let epoch = self.epochs.geometry_epoch;
        let previous = self.caches.interaction_overlay_index_cache.borrow().clone();
        if let Some(cache) = &previous {
            if cache.epoch == epoch && cache.base_epoch == base_epoch && cache.space == space {
                return Arc::clone(cache);
            }
        }
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let reusable = previous.as_ref()
            .filter(|cache| cache.base_epoch == base_epoch && cache.space == space)
            .and_then(|cache| {
                let dirty: HashSet<Handle> = self.replay_since(cache.epoch)?
                    .into_iter().map(|(handle, _)| handle).collect();
                Some((cache, dirty))
            });
        let block = self.interaction_block_handle();
        let frozen: Option<HashSet<Handle>> = self
            .interaction_viewport_frozen_layers()
            .map(|layers| layers.iter().copied().collect());
        let annotation_scale_handle = self.displayed_annotation_scale_handle();
        let all_visible = self.annotation_all_visible();
        let context = std::cell::OnceCell::new();
        let tables: Vec<Arc<point_table::PointTable>> = self
            .tessellation
            .resident_wire_sets
            .borrow()
            .values()
            .filter(|set| set.epoch == epoch && set.block == block && !set.points.is_empty())
            .map(|set| Arc::clone(&set.points))
            .collect();
        let tabled = |handle: &Handle| tables.iter().any(|points| points.contains(handle));
        let mut wires = Vec::new();
        let mut ranges = HashMap::default();
        let mut rebuilt = 0;
        let mut resident_reused = 0;
        for &(handle, kind) in changes {
            if matches!(kind, ChangeKind::Removed) {
                continue;
            }
            let Some(entity) = self.session.document.get_entity(handle) else {
                continue;
            };
            if !self.resident_entity_visible(
                entity, block, frozen.as_ref(), annotation_scale_handle, all_visible,
            ) {
                continue;
            }
            // A plain point is asked of the table it is a row of.
            if tabled(&handle) {
                continue;
            }
            let start = wires.len();
            let old = reusable.as_ref().and_then(|(cache, dirty)| {
                if dirty.contains(&handle) {
                    return None;
                }
                cache.ranges.get(&handle).map(|range| &cache.wires[range.clone()])
            });
            if let Some(old) = old {
                wires.extend_from_slice(old);
            } else {
                // The draw path generally already patched this entity into
                // the current resident set. Its exact geometry is snap-ready,
                // except for hatches whose live boundaries are a separate path.
                let reused = resident.filter(|_| !matches!(entity, EntityType::Hatch(_)))
                    .is_some_and(|source| {
                        let sets = self.tessellation.resident_wire_sets.borrow();
                        let range = sets.values().find(|set| {
                            set.epoch == epoch && Arc::ptr_eq(&set.wires, source)
                        }).and_then(|set| set.layout.as_ref())
                            .and_then(|layout| layout.ranges.get(&handle));
                        if let Some(&(start, len)) = range {
                            if let Some(run) = MemoRun::slots(start, len, source) {
                                wires.extend_from_slice(run);
                                return true;
                            }
                        }
                        false
                    });
                if reused {
                    resident_reused += 1;
                } else {
                    // Keep block instances compact. Pointer queries materialize
                    // only the stubs intersecting their local aperture.
                    rebuilt += 1;
                    wires.extend(self.preview_wires_for_entity(&context, handle));
                    // The preview of a hatch is its boundary alone.
                    if self.display_settings.display_options.hatch_osnap && matches!(entity, EntityType::Hatch(_)) {
                        wires.extend(self.tessellate_one_in(&context, entity));
                    }
                }
            }
            ranges.insert(handle, start..wires.len());
        }
        let wires = Arc::new(wires);
        let tessellation_ms = crate::perf::elapsed_ms(started);
        let index = Arc::new(InteractionIndex::build(&wires));
        let mut slots = HashMap::default();
        let mut next_ordinal: HashMap<u64, u32> = HashMap::default();
        for (position, wire) in wires.iter().enumerate() {
            if let Some(handle) = pipeline::wire_gpu::fast_parse_u64(&wire.name) {
                let ordinal = next_ordinal.entry(handle).or_default();
                slots.insert((handle, *ordinal), position as u32);
                *ordinal += 1;
            }
        }
        let total_ms = crate::perf::elapsed_ms(started);
        if total_ms >= 10.0 {
            crate::perf_record!(
                "[perf] interaction-overlay-build total={total_ms:.1}ms tessellation={tessellation_ms:.1}ms rebuilt={rebuilt} resident_reused={resident_reused} live={} wires={}",
                ranges.len(), wires.len(),
            );
        }
        let cache = Arc::new(InteractionOverlayIndex {
            epoch, base_epoch, space, wires, index, ranges, slots,
        });
        *self.caches.interaction_overlay_index_cache.borrow_mut() = Some(Arc::clone(&cache));
        cache
    }

    fn interaction_overlay_wires(
        &self,
        base_keys: impl IntoIterator<Item = (u64, u32)>,
        changed_keys: impl IntoIterator<Item = (u64, u32)>,
        changes: &[(Handle, ChangeKind)],
        overlay: &InteractionOverlayIndex,
    ) -> OverlayGather {
        enum MemoSliceRef<'a> {
            Owned(&'a Arc<Vec<WireModel>>),
            Slice(&'a Arc<Vec<WireModel>>, usize, usize),
        }
        impl<'a> MemoSliceRef<'a> {
            #[inline]
            fn shared_at(&self, ordinal: usize) -> Option<(&'a Arc<Vec<WireModel>>, u32)> {
                match *self {
                    Self::Owned(wires) => {
                        (ordinal < wires.len()).then_some((wires, ordinal as u32))
                    }
                    Self::Slice(set, start, len) => {
                        (ordinal < len).then_some((set, (start + ordinal) as u32))
                    }
                }
            }
        }

        let changed: HashSet<Handle> = changes.iter().map(|(handle, _)| *handle).collect();
        let memo = self.tessellation.resident_tess_memo.borrow();
        let backing_ref = self.tessellation.resident_memo_backing.borrow();
        let backing_set = backing_ref.set.upgrade();
        let base_iter = base_keys.into_iter();
        let base_hint = base_iter.size_hint().0;
        let mut wires =
            crate::snap::wire_source::SharedWireRuns::with_capacity(base_hint);
        let mut base_slots = HashMap::with_capacity_and_hasher(base_hint, Default::default());
        let mut misses: HashMap<Handle, Vec<u32>> = HashMap::default();
        let mut prev_handle = Handle::NULL;
        let mut prev_hit: Option<MemoSliceRef<'_>> = None;
        let mut prev_valid = false;
        for (handle_value, ordinal) in base_iter {
            let handle = Handle::new(handle_value);
            if handle != prev_handle {
                prev_handle = handle;
                if changed.contains(&handle)
                    || self.entity_temporarily_hidden(handle)
                    || !self.session.document.get_entity(handle).is_some_and(|entity| {
                        self.session.document.layers.get(&entity.common().layer)
                            .is_none_or(|layer| {
                                !crate::scene::render_graph::layer_hides_entity(
                                    &self.session.document,
                                    entity,
                                    layer,
                                )
                            })
                    })
                {
                    prev_valid = false;
                    prev_hit = None;
                } else {
                    prev_valid = true;
                    prev_hit = match memo.get(&handle) {
                        Some(MemoRun::Owned(w)) => Some(MemoSliceRef::Owned(w)),
                        Some(&MemoRun::InSet { start, len }) => backing_set
                            .as_ref()
                            .filter(|set| MemoRun::slots(start, len, set).is_some())
                            .map(|set| MemoSliceRef::Slice(set, start as usize, len as usize)),
                        _ => None,
                    };
                }
            }
            if !prev_valid {
                continue;
            }
            if let Some((run, index)) = prev_hit
                .as_ref()
                .and_then(|hit| hit.shared_at(ordinal as usize))
            {
                base_slots.insert((handle_value, ordinal), wires.len() as u32);
                wires.push(run, index);
            } else {
                misses.entry(handle).or_default().push(ordinal);
            }
        }
        drop(backing_ref);
        drop(memo);
        // A memo miss is uncommon (guard change / legacy source). Preserve
        // correctness without expanding every nearby entity: regenerate that
        // handle, then retain only the exact wire ordinals the base index
        // reported.
        for (handle, ordinals) in misses {
            let entity_wires = Arc::new(
                self.preview_wires_for_entity(&std::cell::OnceCell::new(), handle),
            );
            for ordinal in ordinals {
                if entity_wires.get(ordinal as usize).is_some() {
                    base_slots.insert((handle.value(), ordinal), wires.len() as u32);
                    wires.push(&entity_wires, ordinal);
                }
            }
        }
        let mut changed_slots = HashMap::default();
        for key in changed_keys {
            if let Some(&position) = overlay.slots.get(&key) {
                if let std::collections::hash_map::Entry::Vacant(entry) = changed_slots.entry(key) {
                    entry.insert(wires.len() as u32);
                    wires.push(&overlay.wires, position);
                }
            }
        }
        (Arc::new(wires), base_slots, changed_slots)
    }

    fn indexed_interaction_candidates_xy(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
        allow_pending_empty: bool,
        area_only: bool,
        pick_only: bool,
        snap: Option<SnapQueryCategory>,
    ) -> InteractionCandidates {
        // The stubbed query falls back to the whole unindexed set when no
        // index is cached yet, and that fallback is unrestricted — so it goes
        // through the cache, which passes a genuinely restricted result
        // straight on.
        self.materialize_stubs_cached(self.indexed_interaction_candidates_xy_stubbed(
            wires,
            aabb,
            allow_pending_empty,
            area_only,
            pick_only,
            snap,
        ))
    }

    /// `snap` narrows the query to the object-snap feature indexes (and,
    /// for the live preview, to discrete features only).
    fn indexed_interaction_candidates_xy_stubbed(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
        allow_pending_empty: bool,
        area_only: bool,
        pick_only: bool,
        snap: Option<SnapQueryCategory>,
    ) -> InteractionCandidates {
        let direct = |index: &InteractionIndex, wires| match snap {
            Some(category) => index.query_snap_xy_with_category(wires, aabb, category),
            None if pick_only => index.query_xy_selection_for_materialize(wires, aabb, true),
            None if area_only => index.query_xy_selection_for_materialize(wires, aabb, false),
            None => index.query_xy_for_materialize(wires, aabb),
        };
        if let Some((base_epoch, base, changes)) = self.full_space_interaction_overlay(&wires) {
            let perf = crate::perf::enabled();
            let t0 = iced::time::Instant::now();
            let base_parts = snap.map(|category| base.snap_candidate_parts_xy(aabb, category));
            let keys = match &base_parts {
                Some(parts) => base.snap_candidate_keys(parts),
                None if pick_only => base.query_pick_wire_keys_xy(aabb),
                None => base.query_wire_keys_xy(aabb),
            };
            let key_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let t_changed = iced::time::Instant::now();
            let overlay = self.interaction_overlay_changed_index(base_epoch, &changes, Some(&wires));
            let changed_index = &overlay.index;
            let changed_ms = t_changed.elapsed().as_secs_f64() * 1000.0;
            let changed_parts =
                snap.map(|category| changed_index.snap_candidate_parts_xy(aabb, category));
            let changed_keys = match &changed_parts {
                Some(parts) => changed_index.snap_candidate_keys(parts),
                None if pick_only => changed_index.query_pick_wire_keys_xy(aabb),
                None => changed_index.query_wire_keys_xy(aabb),
            };
            let t_local = iced::time::Instant::now();
            let (local, base_slots, changed_slots) = self.interaction_overlay_wires(
                keys.iter().copied(),
                changed_keys,
                &changes,
                &overlay,
            );
            let local_ms = t_local.elapsed().as_secs_f64() * 1000.0;
            let t_remap = iced::time::Instant::now();
            // `indexed_interaction_candidates_xy` runs `materialize_stubs` next,
            // which discards all primitive ref lists whenever any candidate
            // wire is a stub, so skip remapping them in that case.
            let result = if local.has_any_stub() {
                InteractionCandidates::shared_indexed_all(local, Some(aabb))
            } else {
                match (snap, base_parts, changed_parts) {
                    (Some(category), Some(base_parts), Some(changed_parts)) => {
                        let mut result = base.query_remapped_snap_xy_from_parts_with_category(
                            Arc::clone(&local),
                            &base_slots,
                            base_parts,
                            aabb,
                            category,
                        );
                        result.extend_indexed(
                            changed_index.query_remapped_snap_xy_from_parts_with_category(
                                local,
                                &changed_slots,
                                changed_parts,
                                aabb,
                                category,
                            ),
                        );
                        result
                    }
                    _ if area_only || pick_only => {
                        let mut result = base.query_remapped_xy_area(
                            Arc::clone(&local),
                            &base_slots,
                            aabb,
                            pick_only,
                        );
                        let replacements = changed_index.query_remapped_xy_area(
                            local,
                            &changed_slots,
                            aabb,
                            pick_only,
                        );
                        if pick_only {
                            result.extend_indexed(replacements);
                        } else {
                            result.extend_indexed_area(replacements);
                        }
                        result
                    }
                    _ => {
                        let mut result =
                            base.query_remapped_xy(Arc::clone(&local), &base_slots, aabb);
                        result.extend_indexed(changed_index.query_remapped_xy(
                            local,
                            &changed_slots,
                            aabb,
                        ));
                        result
                    }
                }
            };
            let remap_ms = t_remap.elapsed().as_secs_f64() * 1000.0;
            let total_ms = t0.elapsed().as_secs_f64() * 1000.0;
            if perf && total_ms >= 50.0 {
                crate::perf_record!(
                    "[perf] interaction-overlay {:>7.1}ms keys={} wires={} query={:.1} changed={:.1} gather={:.1} remap={:.1}",
                    total_ms,
                    keys.len(),
                    result.len(),
                    key_ms,
                    changed_ms,
                    local_ms,
                    remap_ms,
                );
            }
            return result;
        }
        if let Some(index) = self.cached_interaction_index(&wires) {
            direct(&index, wires)
        } else {
            self.unindexed_interaction_candidates(wires, allow_pending_empty, snap, Some(aabb))
        }
    }

    /// No index for `wires` yet. A pending-empty caller gets an empty result
    /// while the index builds; the snap preview gets one for any large set,
    /// so it never scans the whole drawing on a pointer move.
    ///
    /// `near` is the region the caller is about to hit-test, when it has one.
    /// Passing it keeps the stub expansion local — the whole-set expansion of
    /// a stub-heavy drawing costs ~190 ms, against 7-13 ms for one aperture.
    fn unindexed_interaction_candidates(
        &self,
        wires: Arc<Vec<WireModel>>,
        allow_pending_empty: bool,
        snap: Option<SnapQueryCategory>,
        near: Option<[f64; 4]>,
    ) -> InteractionCandidates {
        let pending = allow_pending_empty
            && (snap.is_some() && wires.len() > 512
                || self.tessellation.interaction_index_pending_key.get()
                    == Some((self.epochs.geometry_epoch, Arc::as_ptr(&wires) as usize)));
        if pending {
            InteractionCandidates::pending(wires)
        } else {
            match near {
                Some(aabb) => {
                    let sets = self.tessellation.resident_wire_sets.borrow();
                    let bounds = sets.values()
                        .find(|set| Arc::ptr_eq(&set.wires, &wires))
                        .and_then(|set| set.layout.as_ref())
                        .map_or(&[][..], |layout| layout.grip_bounds.as_slice());
                    InteractionCandidates::near_with_slot_bounds(wires, aabb, bounds)
                }
                None => InteractionCandidates::all(wires),
            }
        }
    }

    fn indexed_interaction_candidates_screen(
        &self,
        wires: Arc<Vec<WireModel>>,
        screen_rect: [f32; 4],
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        allow_pending_empty: bool,
        snap: Option<SnapQueryCategory>,
    ) -> InteractionCandidates {
        let candidates = self.indexed_interaction_candidates_screen_stubbed(
            wires,
            screen_rect,
            view_rot,
            eye,
            bounds,
            allow_pending_empty,
            snap,
        );
        if snap.is_some() && candidates.screen_query().is_some() {
            candidates.materialize_screen_snap_stubs()
        } else {
            self.materialize_stubs_cached(candidates)
        }
    }

    fn indexed_interaction_candidates_screen_stubbed(
        &self,
        wires: Arc<Vec<WireModel>>,
        screen_rect: [f32; 4],
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        allow_pending_empty: bool,
        snap: Option<SnapQueryCategory>,
    ) -> InteractionCandidates {
        let direct = |index: &InteractionIndex, wires| match snap {
            Some(category) => index.query_snap_screen_with_category(
                wires,
                screen_rect,
                view_rot,
                eye,
                bounds,
                category,
            ),
            None => index.query_pick_screen(wires, screen_rect, view_rot, eye, bounds),
        };
        if let Some((base_epoch, base, changes)) = self.full_space_interaction_overlay(&wires) {
            #[cfg(not(target_arch = "wasm32"))]
            if snap.is_some() && allow_pending_empty && !base.snap_screen_ready() {
                base.prepare_screen_in_background();
                return InteractionCandidates::pending(wires);
            }
            let perf = crate::perf::enabled();
            let t0 = iced::time::Instant::now();
            let base_parts = snap.map(|category| {
                base.snap_candidate_parts_screen(screen_rect, view_rot, eye, bounds, category)
            });
            let keys = match &base_parts {
                Some(parts) => base.snap_candidate_keys(parts),
                None => base.query_wire_keys_screen(screen_rect, view_rot, eye, bounds),
            };
            let key_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let t_changed = iced::time::Instant::now();
            let overlay = self.interaction_overlay_changed_index(base_epoch, &changes, Some(&wires));
            let changed_index = &overlay.index;
            #[cfg(not(target_arch = "wasm32"))]
            if snap.is_some() && allow_pending_empty && !changed_index.snap_screen_ready()
                && (overlay.wires.len() >= Self::INTERACTION_INDEX_MIN_WIRES
                    || InteractionIndex::estimated_work(&overlay.wires) >= Self::INTERACTION_INDEX_MIN_WORK)
            {
                changed_index.prepare_screen_in_background();
                return InteractionCandidates::pending(wires);
            }
            let changed_ms = t_changed.elapsed().as_secs_f64() * 1000.0;
            let changed_parts = snap.map(|category| {
                changed_index.snap_candidate_parts_screen(
                    screen_rect,
                    view_rot,
                    eye,
                    bounds,
                    category,
                )
            });
            let changed_keys = match &changed_parts {
                Some(parts) => changed_index.snap_candidate_keys(parts),
                None => changed_index.query_wire_keys_screen(screen_rect, view_rot, eye, bounds),
            };
            let t_local = iced::time::Instant::now();
            let (local, base_slots, changed_slots) = self.interaction_overlay_wires(
                keys.iter().copied(),
                changed_keys,
                &changes,
                &overlay,
            );
            let local_ms = t_local.elapsed().as_secs_f64() * 1000.0;
            let t_remap = iced::time::Instant::now();
            let result = match (snap, base_parts, changed_parts) {
                (Some(category), Some(base_parts), Some(changed_parts)) => {
                    let mut result = base.query_remapped_snap_screen_from_parts_with_category(
                        Arc::clone(&local),
                        &base_slots,
                        base_parts,
                        screen_rect,
                        view_rot,
                        eye,
                        bounds,
                        category,
                    );
                    result.extend_indexed(
                        changed_index.query_remapped_snap_screen_from_parts_with_category(
                            local,
                            &changed_slots,
                            changed_parts,
                            screen_rect,
                            view_rot,
                            eye,
                            bounds,
                            category,
                        ),
                    );
                    result
                }
                _ => {
                    let mut result = base.query_remapped_screen(
                        Arc::clone(&local),
                        &base_slots,
                        screen_rect,
                        view_rot,
                        eye,
                        bounds,
                    );
                    result.extend_indexed(changed_index.query_remapped_screen(
                        local,
                        &changed_slots,
                        screen_rect,
                        view_rot,
                        eye,
                        bounds,
                    ));
                    result
                }
            };
            let remap_ms = t_remap.elapsed().as_secs_f64() * 1000.0;
            let total_ms = t0.elapsed().as_secs_f64() * 1000.0;
            if perf && total_ms >= 50.0 {
                crate::perf_record!(
                    "[perf] interaction-overlay {:>7.1}ms keys={} wires={} query={:.1} changed={:.1} gather={:.1} remap={:.1}",
                    total_ms,
                    keys.len(),
                    result.len(),
                    key_ms,
                    changed_ms,
                    local_ms,
                    remap_ms,
                );
            }
            return result;
        }
        let t_query = crate::perf::enabled().then(iced::time::Instant::now);
        let (path, result) = if let Some(index) = self.cached_interaction_index(&wires) {
            #[cfg(not(target_arch = "wasm32"))]
            if snap.is_some() && allow_pending_empty && !index.snap_screen_ready() {
                index.prepare_screen_in_background();
                return InteractionCandidates::pending(wires);
            }
            ("indexed", direct(&index, wires))
        } else {
            ("unindexed", self.unindexed_interaction_candidates(wires, allow_pending_empty, snap, None))
        };
        if crate::perf::elapsed_ms(t_query) >= 10.0 {
            crate::perf_record!(
                "[perf] pick-screen {path} {:.1}ms candidates={}",
                crate::perf::elapsed_ms(t_query),
                result.len()
            );
        }
        result
    }

    fn indexed_interaction_pick_radius(
        &self,
        wires: &Arc<Vec<WireModel>>,
        base_radius_px: f32,
        viewport_height_px: f32,
        include_line_weight: bool,
    ) -> f32 {
        if let Some((base_epoch, base, changes)) = self.full_space_interaction_overlay(wires) {
            let overlay = self.interaction_overlay_changed_index(base_epoch, &changes, Some(wires));
            base.pick_radius_px(
                overlay.index.pick_radius_px(base_radius_px, viewport_height_px, include_line_weight),
                viewport_height_px,
                include_line_weight,
            )
        } else {
            self.cached_interaction_index(wires)
                .map_or(base_radius_px, |index| {
                    index.pick_radius_px(base_radius_px, viewport_height_px, include_line_weight)
                })
        }
    }

    fn interaction_source_is_resident(
        &self,
        wires: &Arc<Vec<WireModel>>,
        screen_height_px: f32,
    ) -> bool {
        if self.session.current_layout == "Model" {
            return self.is_bounded_model_source(wires) || self.is_resident_wire_set(wires);
        }
        match self.session.active_viewport {
            Some(viewport) => {
                let resident = self.model_wires_for_viewport_arc(viewport, screen_height_px);
                Arc::ptr_eq(&resident.wires, wires) || self.is_off_plan_set(wires)
            }
            None => Arc::ptr_eq(&self.paper_sheet_wires_arc().wires, wires),
        }
    }

    /// Takes the parked memo as the live one, none being live, when it was
    /// parked under background `bg` and the journal can bring it up to date.
    /// Returns the guard parts it stands at.
    fn adopt_parked_memo(&self, bg: u64) -> Option<(u64, u64, u64)> {
        let t = &self.tessellation;
        let parked = t.parked_resident_memo.borrow_mut().take()?;
        if parked.parts.2 != bg || parked.drops != t.resident_memo_drops.get() {
            *t.parked_resident_memo.borrow_mut() = Some(parked);
            return None;
        }
        let changes = if parked.epoch == self.epochs.geometry_epoch {
            Vec::new()
        } else {
            match self.replay_since(parked.epoch) {
                Some(changes) => changes,
                None => {
                    *t.parked_resident_memo.borrow_mut() = Some(parked);
                    return None;
                }
            }
        };
        Some(self.install_unparked_memo(*parked, &changes))
    }

    /// Makes `parked` the live memo, less the runs `changes` and the dirty
    /// dependants reach. Returns the guard parts it stands at.
    fn install_unparked_memo(
        &self,
        mut parked: ParkedMemo,
        changes: &[(Handle, ChangeKind)],
    ) -> (u64, u64, u64) {
        let t = &self.tessellation;
        for (handle, _) in changes {
            parked.memo.remove(handle);
        }
        for handle in self.caches.dependency_dirty.borrow().iter() {
            parked.memo.remove(handle);
        }
        // `InSet` runs are read back only from the content they were parked
        // over: a set patched since may have moved them.
        let current_gen = t
            .resident_wire_sets
            .try_borrow()
            .ok()
            .and_then(|sets| backing_gen(&sets, &parked.backing));
        if parked.backing_gen.is_none() || current_gen != parked.backing_gen {
            parked.backing = MemoBacking::default();
        }
        crate::perf_record!(
            "[perf] memo-unpark runs={} changes={} backing={}",
            parked.memo.len(),
            changes.len(),
            parked.backing.set.strong_count() > 0
        );
        *t.resident_tess_memo.borrow_mut() = parked.memo;
        *t.resident_memo_backing.borrow_mut() = parked.backing;
        t.resident_tess_atlas.set(parked.atlas);
        t.resident_tess_complex_lt.set(parked.complex_lt);
        parked.parts
    }

    /// The background a resident build tessellates under moved: park the live
    /// memo, and take back the one parked under the new background when the
    /// journal can still bring it up to date. Returns the guard parts the live
    /// memo now stands at, for the partial drops that follow.
    fn swap_resident_memo_for_bg(&self, bg: u64, current: (u64, u64, u64)) -> (u64, u64, u64) {
        let t = &self.tessellation;
        let drops = t.resident_memo_drops.get();
        let parked = t.parked_resident_memo.borrow_mut().take();
        let unparked = parked
            .filter(|parked| parked.parts.2 == bg && parked.drops == drops)
            .and_then(|parked| {
                let changes = if parked.epoch == self.epochs.geometry_epoch {
                    Vec::new()
                } else {
                    self.replay_since(parked.epoch)?
                };
                Some((parked, changes))
            });
        let sets = t.resident_wire_sets.try_borrow().ok();
        let gen_of = |backing: &MemoBacking| sets.as_deref().and_then(|sets| backing_gen(sets, backing));
        let (memo, backing) = if unparked.is_some() {
            (
                std::mem::take(&mut *t.resident_tess_memo.borrow_mut()),
                std::mem::take(&mut *t.resident_memo_backing.borrow_mut()),
            )
        } else {
            (t.resident_tess_memo.borrow().clone(), t.resident_memo_backing.borrow().clone())
        };
        let live = ParkedMemo {
            backing_gen: gen_of(&backing),
            memo,
            backing,
            parts: current,
            atlas: t.resident_tess_atlas.get(),
            complex_lt: t.resident_tess_complex_lt.get(),
            epoch: self.epochs.geometry_epoch,
            drops,
        };
        drop(sets);
        let parts = match unparked {
            Some((parked, changes)) => self.install_unparked_memo(*parked, &changes),
            None => current,
        };
        *t.parked_resident_memo.borrow_mut() = Some(Box::new(live));
        parts
    }

    /// Runs the live resident memo just lost past the journal, gone from the
    /// parked one too.
    pub(crate) fn forget_parked_memo_runs<'a>(&self, handles: impl IntoIterator<Item = &'a Handle>) {
        if let Some(parked) = self.tessellation.parked_resident_memo.borrow_mut().as_mut() {
            for handle in handles {
                parked.memo.remove(handle);
            }
        }
    }

    /// The resident memo lost runs the geometry journal does not name: a
    /// parked memo can no longer be brought up to date.
    /// A reference's runs bake its members' ranks from the depth map, so a
    /// rebuild of the map that moved depths without an edit of the reference
    /// (a pasted block's members after BCLOSE, #5167) drops both memos, as a
    /// geometry bump does. Rare: incremental adds keep every depth.
    pub(crate) fn drop_memos_for_moved_depths(&self) {
        self.draw_depth_map();
        let generation = self.draw_depth_generation();
        if self.tessellation.memo_depth_generation.replace(generation) != generation {
            self.tessellation.tess_memo.borrow_mut().clear();
            self.tessellation.resident_tess_memo.borrow_mut().clear();
            *self.tessellation.resident_memo_backing.borrow_mut() = MemoBacking::default();
            self.note_resident_memo_drop();
        }
    }

    pub(crate) fn note_resident_memo_drop(&self) {
        let drops = &self.tessellation.resident_memo_drops;
        drops.set(drops.get() + 1);
        self.tessellation.parked_resident_memo.borrow_mut().take();
    }

    /// Drop the memoized runs whose tessellation follows the annotation scale
    /// (annotative objects, hatches, complex linetypes, and the references
    /// placing them), as a CANNOSCALE change invalidates them.
    fn drop_memo_runs_of_annotation(&self, memo: &mut slot_table::MemoRuns) {
        if memo.is_empty() {
            return;
        }
        let before = memo.len();
        if let Some(index) = self.caches.dependency_index_cache.borrow().as_ref() {
            for handle in index.annotation_wires.renders() {
                memo.remove(&handle);
            }
            for handle in self.caches.dependency_dirty.borrow().iter() {
                memo.remove(handle);
            }
            crate::perf_record!(
                "[perf] memo-anno-drop indexed=true dropped={} of {before}",
                before - memo.len()
            );
            return;
        }
        // No index at hand (an edit dropped it): decide from each object
        // rather than rebuilding the index, which took 600 ms on a layout
        // switch. Anything drawn through a block may hold annotative
        // members, so all of those go, as the index's block users would.
        let document = &self.session.document;
        let complex_possible = crate::catalog::linetypes::defines_complex_lt(document);
        let mut complex: std::collections::HashMap<&str, bool> = std::collections::HashMap::new();
        memo.retain(|handle, _| {
            let Some(entity) = document.get_entity(*handle) else {
                return false;
            };
            if matches!(
                entity,
                EntityType::Insert(_)
                    | EntityType::Dimension(_)
                    | EntityType::MultiLeader(_)
                    | EntityType::Table(_)
                    | EntityType::Solid3D(_)
                    | EntityType::Surface(_)
                    | EntityType::Hatch(_)
                    | EntityType::MLine(_)
            ) || crate::scene::annotative::is_annotative(document, entity)
                || self.scale_reaches_plain_object(entity)
            {
                return false;
            }
            if complex_possible {
                let name = view::render::linetype_name_for_viewport(document, entity, None);
                let is_complex = *complex.entry(name).or_insert_with(|| {
                    crate::catalog::linetypes::resolve_complex_lt(document, name).is_some()
                });
                if is_complex {
                    return false;
                }
            }
            true
        });
        crate::perf_record!(
            "[perf] memo-anno-drop indexed=false dropped={} of {before}",
            before - memo.len()
        );
    }

    /// Build the fill pick index while the drawing is still loading: it walks
    /// every block reference's fills (~115 ms on 500k objects), which the
    /// first hover after opening used to pay mid-gesture.
    pub fn warm_interaction_caches(&self) {
        let _ = self.interaction_handle_index();
    }

    fn interaction_handle_index(
        &self,
    ) -> Arc<crate::scene::pick::interaction_index::InteractionHandleIndex> {
        let space_key = self.interaction_fill_space_key();
        {
            let reuse = {
                let cache = self.caches.interaction_handle_index_cache.borrow();
                match cache.iter().find(|(_, space, _)| *space == space_key) {
                    Some((epoch, _, index))
                        if self.category_cache_valid(
                                *epoch,
                                CACHE_CATEGORY_INTERACTION,
                                |handle| {
                                    self.models.hatches.contains_key(&handle)
                                        || self.models.meshes.contains_key(&handle)
                                        || self.models.block_meshes.contains_key(&handle)
                                        || matches!(
                                            self.session.document.get_entity(handle),
                                            Some(EntityType::Insert(_))
                                        )
                                },
                            ) =>
                    {
                        Some(Arc::clone(index))
                    }
                    _ => None,
                }
            };
            if let Some(index) = reuse {
                if let Some((epoch, _, _)) = self
                    .caches
                    .interaction_handle_index_cache
                    .borrow_mut()
                    .iter_mut()
                    .find(|(_, space, _)| *space == space_key)
                {
                    *epoch = self.epochs.geometry_epoch;
                }
                return index;
            }
        }
        let rebuild_started = crate::perf::enabled().then(iced::time::Instant::now);
        use crate::par::prelude::*;
        let boxed = |(handle, hatch): (Handle, &HatchModel)| {
            hatch_interaction_aabb(hatch).map(|[min_x, min_y, max_x, max_y]| {
                (handle.value(), [min_x, min_y, 0.0, max_x, max_y, 0.0])
            })
        };
        let interactive = self.hatch_interaction_filter();
        // A fill on the sheet is picked where the sheet draws it.
        let drawn = self.sheet_drawn_hatch_model();
        let direct: Vec<(Handle, std::borrow::Cow<'_, HatchModel>)> = self
            .models
            .hatches
            .iter()
            .filter(|(&handle, _)| interactive(handle))
            .map(|(&handle, hatch)| {
                let on_sheet = drawn(handle, hatch).map(std::borrow::Cow::Owned);
                (handle, on_sheet.unwrap_or(std::borrow::Cow::Borrowed(hatch)))
            })
            .collect();
        let mut entries: Vec<(u64, [f64; 6])> =
            direct.par_iter().filter_map(|(handle, hatch)| boxed((*handle, hatch))).collect();
        let direct_ms = crate::perf::elapsed_ms(rebuild_started);
        let placed = self.insert_hatches_for_click();
        let placed: Vec<(Handle, &HatchModel)> = placed
            .iter()
            .flat_map(|(&handle, hatches)| hatches.iter().map(move |hatch| (handle, hatch)))
            .collect();
        entries.extend(placed.par_iter().filter_map(|&fill| boxed(fill)).collect::<Vec<_>>());
        let inserts_ms = crate::perf::elapsed_ms(rebuild_started);
        let index =
            Arc::new(crate::scene::pick::interaction_index::InteractionHandleIndex::build(entries));
        if rebuild_started.is_some() {
            crate::perf_record!(
                "[perf] handle-index rebuild direct={:.1}ms through-inserts={:.1}ms total={:.1}ms",
                direct_ms,
                inserts_ms,
                crate::perf::elapsed_ms(rebuild_started),
            );
        }
        keep_by_space(
            &mut self.caches.interaction_handle_index_cache.borrow_mut(),
            (self.epochs.geometry_epoch, space_key, Arc::clone(&index)),
        );
        index
    }

    /// Cursor-local interaction candidates. `radius_px` is supplied by the
    /// consumer (OSNAP aperture or click tolerance), avoiding the old fixed
    /// 64-pixel neighbourhood. Returned wires stay borrowed from `wires`;
    /// no heavyweight `WireModel` clone occurs.
    pub fn interaction_candidates_near(
        &self,
        wires: impl Into<WireSet>,
        cursor: glam::DVec3,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        radius_px: f32,
    ) -> crate::scene::pick::interaction_index::InteractionCandidates {
        self.interaction_candidates_near_impl(
            wires,
            cursor,
            view_rot,
            eye,
            bounds,
            radius_px,
            false,
            false,
            Some(SnapQueryCategory::Full),
        )
    }

    /// A full preview query may defer while its projected index is built.
    /// Clicks continue to use the authoritative, synchronous query above.
    pub fn interaction_snap_hover_candidates_near(
        &self,
        wires: impl Into<WireSet>,
        cursor: glam::DVec3,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        radius_px: f32,
        allow_pending: bool,
    ) -> InteractionCandidates {
        self.interaction_candidates_near_impl(
            wires, cursor, view_rot, eye, bounds, radius_px,
            false,
            allow_pending,
            Some(SnapQueryCategory::Full),
        )
    }

    /// Return moving-pointer candidates and whether they cover Intersection.
    /// Start with the discrete query so a dense aperture can skip fetching
    /// general wires and tessellated segments that would exceed the budget.
    pub fn interaction_snap_preview_candidates_near(
        &self,
        wires: impl Into<WireSet>,
        cursor: glam::DVec3,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        radius_px: f32,
        include_intersections: bool,
    ) -> (InteractionCandidates, bool) {
        let wires = wires.into();
        let query = |wires: WireSet, category| {
            self.interaction_candidates_near_impl(
                wires,
                cursor,
                view_rot,
                eye,
                bounds,
                radius_px,
                false,
                true,
                Some(category),
            )
        };
        let discrete = query(wires.clone(), SnapQueryCategory::DiscretePreview);
        if !include_intersections {
            return (discrete, false);
        }
        if !discrete.is_indexed() {
            // The unindexed solver budgets only wires near the cursor.
            return (discrete, true);
        }
        if discrete.len() > crate::snap::LIVE_INTERSECTION_MAX_WIRES
            || discrete.is_pending()
        {
            return (discrete, false);
        }
        (query(wires, SnapQueryCategory::Full), true)
    }

    pub fn interaction_pick_candidates_near(
        &self,
        wires: impl Into<WireSet>,
        cursor: glam::DVec3,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        radius_px: f32,
    ) -> crate::scene::pick::interaction_index::InteractionCandidates {
        self.interaction_candidates_near_impl(
            wires,
            cursor,
            view_rot,
            eye,
            bounds,
            radius_px,
            self.lineweights_shown(),
            false,
            None,
        )
    }

    pub fn interaction_hover_candidates_near(
        &self,
        wires: impl Into<WireSet>,
        cursor: glam::DVec3,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        radius_px: f32,
    ) -> crate::scene::pick::interaction_index::InteractionCandidates {
        self.interaction_candidates_near_impl(
            wires,
            cursor,
            view_rot,
            eye,
            bounds,
            radius_px,
            self.lineweights_shown(),
            true,
            None,
        )
    }

    /// The wire candidates and, after them, the wires of the plain points in
    /// reach of the cursor, which are found without an index of their own.
    #[allow(clippy::too_many_arguments)]
    fn interaction_candidates_near_impl(
        &self,
        source: impl Into<WireSet>,
        cursor: glam::DVec3,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        radius_px: f32,
        include_line_weight: bool,
        allow_pending_empty: bool,
        snap: Option<SnapQueryCategory>,
    ) -> InteractionCandidates {
        let WireSet { wires, points } = source.into();
        let candidates = self.wire_candidates_near(
            wires,
            cursor,
            view_rot,
            eye,
            bounds,
            radius_px,
            include_line_weight,
            allow_pending_empty,
            snap,
        );
        let candidates = self.without_hidden_clouds(candidates);
        if points.is_empty() {
            return candidates;
        }
        let half_width = if include_line_weight { points.max_line_weight_px() * 0.5 } else { 0.0 };
        let area = PointArea::around(cursor, radius_px.max(half_width), view_rot, eye, bounds);
        match area {
            Some(area) => candidates.with_points(points.wires_near(&area, snap.is_some())),
            None => candidates,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn wire_candidates_near(
        &self,
        wires: Arc<Vec<WireModel>>,
        cursor: glam::DVec3,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        radius_px: f32,
        include_line_weight: bool,
        allow_pending_empty: bool,
        snap: Option<SnapQueryCategory>,
    ) -> InteractionCandidates {
        let t_stage = crate::perf::enabled().then(iced::time::Instant::now);
        let resident = self.interaction_source_is_resident(&wires, bounds.height);
        let resident_ms = crate::perf::elapsed_ms(t_stage);
        // Short-circuits as before: only asked when the source is resident.
        let worthwhile = resident && self.interaction_index_worthwhile(&wires);
        let worthwhile_ms = crate::perf::elapsed_ms(t_stage);
        if worthwhile_ms >= 10.0 {
            crate::perf_record!("[perf] pick-stages resident={resident_ms:.1} worthwhile={worthwhile_ms:.1}");
        }
        if !resident || !worthwhile {
            if crate::perf::enabled() {
                crate::perf_record!(
                    "[perf] pick-unindexed resident={} worthwhile={} wires={}",
                    resident,
                    worthwhile,
                    wires.len(),
                );
            }
            return self.materialize_stubs_cached(InteractionCandidates::all(wires));
        }
        let flat_ortho = view_rot.z_axis.x.abs() < 1e-9
            && view_rot.z_axis.y.abs() < 1e-9
            && (view_rot.w_axis.w - 1.0).abs() < 1e-6;
        // Flat picks bring marker wires in separately. One large PDSIZE
        // marker should never expand the search for every ordinary edge.
        let radius_px = if snap.is_some() {
            radius_px
        } else {
            self.indexed_interaction_pick_radius(
                &wires,
                radius_px,
                if flat_ortho { 0.0 } else { bounds.height },
                include_line_weight,
            )
        };
        if crate::perf::elapsed_ms(t_stage) >= 10.0 {
            crate::perf_record!("[perf] pick-stages radius-done={:.1}", crate::perf::elapsed_ms(t_stage));
        }
        if !flat_ortho {
            let clip = view_rot * (cursor - eye).as_vec3().extend(1.0);
            if !clip.is_finite() || clip.w <= 1e-6 {
                return self.materialize_stubs_cached(self.unindexed_interaction_candidates(
                    wires,
                    allow_pending_empty,
                    snap,
                    None,
                ));
            }
            let ndc = clip.truncate() / clip.w;
            let screen = iced::Point::new(
                (ndc.x + 1.0) * 0.5 * bounds.width,
                (1.0 - ndc.y) * 0.5 * bounds.height,
            );
            let radius = radius_px.max(0.0);
            return self.indexed_interaction_candidates_screen(
                wires,
                [
                    screen.x - radius,
                    screen.y - radius,
                    screen.x + radius,
                    screen.y + radius,
                ],
                view_rot,
                eye,
                bounds,
                allow_pending_empty,
                snap,
            );
        }
        let world_x_px = ((view_rot.x_axis.x * bounds.width * 0.5).powi(2)
            + (view_rot.x_axis.y * bounds.height * 0.5).powi(2))
        .sqrt();
        let world_y_px = ((view_rot.y_axis.x * bounds.width * 0.5).powi(2)
            + (view_rot.y_axis.y * bounds.height * 0.5).powi(2))
        .sqrt();
        let s = world_x_px.min(world_y_px);
        if s <= 1e-6 {
            return self.materialize_stubs_cached(self.unindexed_interaction_candidates(
                wires,
                allow_pending_empty,
                snap,
                None,
            ));
        }
        let radius = radius_px.max(0.0) as f64 / s as f64;
        let query = [
            cursor.x - radius,
            cursor.y - radius,
            cursor.x + radius,
            cursor.y + radius,
        ];
        self.indexed_interaction_candidates_xy(
            wires,
            query,
            allow_pending_empty,
            false,
            snap.is_none(),
            snap,
        )
    }

    /// Shared rectangular broad phase for box/lasso/fence and command windows.
    /// Flat orthographic views query world XY; tilted/perspective views query
    /// projected 3D bounds using the supplied screen rectangle.
    /// Candidates for an area selection: box, crossing, fence and lasso.
    ///
    /// Every caller feeds the result to the box/fence hit tests and to
    /// `interaction_candidate_handles`, none of which snap, so the flat-ortho
    /// path asks for the reduced category set. A caller that needs snapping
    /// belongs on `interaction_candidates_near` instead.
    ///
    /// These are the wires of a set. Its plain points are asked with
    /// [`point_table::PointTable::handles_hit`].
    pub fn interaction_box_candidates(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
        screen_rect: [f32; 4],
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
    ) -> crate::scene::pick::interaction_index::InteractionCandidates {
        let flat_ortho = view_rot.z_axis.x.abs() < 1e-9
            && view_rot.z_axis.y.abs() < 1e-9
            && (view_rot.w_axis.w - 1.0).abs() < 1e-6;
        if flat_ortho && self.interaction_source_is_resident(&wires, bounds.height) {
            if let Some(index) = self.cached_interaction_index(&wires) {
                let pad_px = self.indexed_interaction_pick_radius(&wires, 0.0, bounds.height, true);
                let x = ((view_rot.x_axis.x * bounds.width * 0.5).powi(2)
                    + (view_rot.x_axis.y * bounds.height * 0.5).powi(2))
                .sqrt();
                let y = ((view_rot.y_axis.x * bounds.width * 0.5).powi(2)
                    + (view_rot.y_axis.y * bounds.height * 0.5).powi(2))
                .sqrt();
                let scale = x.min(y);
                if scale > 1e-6 {
                    let pad = pad_px as f64 / scale as f64;
                    let padded = [aabb[0] - pad, aabb[1] - pad, aabb[2] + pad, aabb[3] + pad];
                    let candidates = self.materialize_stubs_cached(index.query_xy_box_wires(wires, padded));
                    return self.without_hidden_clouds(candidates);
                }
            }
        }
        self.interaction_candidates_in_aabb(wires, aabb, screen_rect, view_rot, eye, bounds)
    }

    /// `interaction_box_candidates` for a crossing box. In a tilted or
    /// perspective view the block copies that project wholly inside the box
    /// come back as caught handles instead of expanded candidates: the box
    /// catches them whatever their wires are, and expanding 50 000 of them
    /// was most of a whole-drawing crossing window (#1872).
    pub fn interaction_crossing_box_candidates(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
        screen_rect: [f32; 4],
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
    ) -> (
        crate::scene::pick::interaction_index::InteractionCandidates,
        Vec<Handle>,
    ) {
        let flat_ortho = view_rot.z_axis.x.abs() < 1e-9
            && view_rot.z_axis.y.abs() < 1e-9
            && (view_rot.w_axis.w - 1.0).abs() < 1e-6;
        if flat_ortho
            || !self.interaction_source_is_resident(&wires, bounds.height)
            || !self.interaction_index_worthwhile(&wires)
        {
            let candidates =
                self.interaction_box_candidates(wires, aabb, screen_rect, view_rot, eye, bounds);
            return (candidates, Vec::new());
        }
        let pad_px = self.indexed_interaction_pick_radius(&wires, 0.0, bounds.height, true);
        let mut candidates = self.indexed_interaction_candidates_screen_stubbed(
            wires,
            [
                screen_rect[0] - pad_px,
                screen_rect[1] - pad_px,
                screen_rect[2] + pad_px,
                screen_rect[3] + pad_px,
            ],
            view_rot,
            eye,
            bounds,
            false,
            None,
        );
        // The pane clips the box, so a copy counts as inside only within
        // both.
        let inner = [
            screen_rect[0].max(0.0),
            screen_rect[1].max(0.0),
            screen_rect[2].min(bounds.width),
            screen_rect[3].min(bounds.height),
        ];
        let mut caught = Vec::new();
        if inner[0] <= inner[2] && inner[1] <= inner[3] {
            let frustum = crate::scene::pick::interaction_index::ScreenRectFrustum::new(
                inner, view_rot, eye, bounds,
            );
            let mut seen = HashSet::default();
            for name in candidates.take_contained_stubs(&frustum) {
                if let Some(handle) = Self::handle_from_wire_name(&name) {
                    if seen.insert(handle) {
                        caught.push(handle);
                    }
                }
            }
        }
        (self.without_hidden_clouds(self.materialize_stubs_cached(candidates)), caught)
    }

    /// An already prepared resident index is required by incremental box
    /// previews. Its identity also invalidates a preview when an index is
    /// replaced asynchronously during the gesture.
    pub fn box_preview_interaction_index(
        &self,
        wires: &Arc<Vec<WireModel>>,
        height: f32,
    ) -> Option<Arc<crate::scene::pick::interaction_index::InteractionIndex>> {
        self.interaction_source_is_resident(wires, height)
            .then(|| self.cached_interaction_index(wires))
            .flatten()
    }

    /// Fills and solid meshes have selection paths beyond the wire index.
    /// Recheck them conservatively instead of assuming their wire bounds
    /// describe every filled/instanced part of an entity.
    pub fn box_preview_non_wire_handles(&self) -> HashSet<Handle> {
        let mut handles: HashSet<Handle> = self.models.hatches.keys().copied().collect();
        handles.extend(self.insert_hatches_for_click().keys().copied());
        handles.extend(
            self.interaction_meshes_arc()
                .iter()
                .filter_map(|set| set.entity_handle()),
        );
        handles
    }

    pub fn interaction_candidates_in_aabb(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
        screen_rect: [f32; 4],
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
    ) -> crate::scene::pick::interaction_index::InteractionCandidates {
        let flat_ortho = view_rot.z_axis.x.abs() < 1e-9
            && view_rot.z_axis.y.abs() < 1e-9
            && (view_rot.w_axis.w - 1.0).abs() < 1e-6;
        if !self.interaction_source_is_resident(&wires, bounds.height)
            || !self.interaction_index_worthwhile(&wires)
        {
            return self.without_hidden_clouds(self.materialize_stubs_cached(
                crate::scene::pick::interaction_index::InteractionCandidates::all(wires),
            ));
        }
        let pad_px = self.indexed_interaction_pick_radius(&wires, 0.0, bounds.height, true);
        let candidates = if flat_ortho {
            let world_x_px = ((view_rot.x_axis.x * bounds.width * 0.5).powi(2)
                + (view_rot.x_axis.y * bounds.height * 0.5).powi(2))
            .sqrt();
            let world_y_px = ((view_rot.y_axis.x * bounds.width * 0.5).powi(2)
                + (view_rot.y_axis.y * bounds.height * 0.5).powi(2))
            .sqrt();
            let scale = world_x_px.min(world_y_px);
            let pad = if scale > 1e-6 {
                pad_px as f64 / scale as f64
            } else {
                0.0
            };
            self.indexed_interaction_candidates_xy(
                wires,
                [aabb[0] - pad, aabb[1] - pad, aabb[2] + pad, aabb[3] + pad],
                false,
                true,
                false,
                None,
            )
        } else {
            self.indexed_interaction_candidates_screen(
                wires,
                [
                    screen_rect[0] - pad_px,
                    screen_rect[1] - pad_px,
                    screen_rect[2] + pad_px,
                    screen_rect[3] + pad_px,
                ],
                view_rot,
                eye,
                bounds,
                false,
                None,
            )
        };
        self.without_hidden_clouds(candidates)
    }

    pub fn interaction_candidate_handles(
        &self,
        candidates: &crate::scene::pick::interaction_index::InteractionCandidates,
    ) -> Option<HashSet<Handle>> {
        let handles = self.interaction_candidate_handles_all(candidates);
        // Reference-only entities (API v9) are plugin-owned display geometry:
        // their fills, solids and instanced meshes are not pickable, so the
        // click/hover fallback paths that consume this set skip them and a
        // click passes through to the editable entity underneath.
        handles.map(|mut handles| {
            handles.retain(|h| !self.session.is_reference_only(*h));
            handles
        })
    }

    fn interaction_candidate_handles_all(
        &self,
        candidates: &crate::scene::pick::interaction_index::InteractionCandidates,
    ) -> Option<HashSet<Handle>> {
        let mut handles: HashSet<Handle> = candidates
            .iter()
            .filter_map(|wire| Self::handle_from_wire_name(&wire.name))
            .collect();
        if candidates.is_indexed()
            && candidates.query_aabb().is_none()
            && candidates.screen_query().is_none()
        {
            return Some(handles);
        }
        if let Some(aabb) = candidates.query_aabb() {
            let index = self.entity_index();
            handles.extend(index.tree.query_rect(aabb));
            handles.extend(
                self.interaction_handle_index()
                    .query_xy(aabb)
                    .into_iter()
                    .map(Handle::new),
            );
            return Some(handles);
        }
        let (screen_rect, view_rot, eye, bounds) = candidates.screen_query()?;
        handles.extend(
            self.interaction_handle_index()
                .query_screen(screen_rect, view_rot, eye, bounds)
                .into_iter()
                .map(Handle::new),
        );
        Some(handles)
    }

    /// Handles whose geometry meets a world-XY box. The wire candidates are a
    /// broad phase: a wire without a finite box (an INSERT's snap carrier, a
    /// dimension part) comes back for any box, and an unindexed set returns
    /// every wire. STRETCH took all of them, so every block in the drawing
    /// joined it and vanished from its preview (#1891).
    pub fn interaction_handles_in_world_aabb(&self, aabb: [f64; 4]) -> HashSet<Handle> {
        let WireSet { wires, points } = self.whole_hit_test_wires();
        let candidates =
            self.without_hidden_clouds(self.indexed_interaction_candidates_xy(wires, aabb, false, false, false, None));
        let points = points.wires_in(&aabb, points.stored_reach());
        let mut handles: HashSet<Handle> = candidates
            .iter()
            .chain(&points)
            .filter(|wire| wire_meets_xy_box(wire, aabb))
            .filter_map(|wire| Self::handle_from_wire_name(&wire.name))
            .collect();
        let insert_hatches = self.insert_hatches_for_click();
        let meshes = self.interaction_meshes_arc();
        let interactive = self.hatch_interaction_filter();
        handles.extend(
            self.interaction_handle_index()
                .query_xy(aabb)
                .into_iter()
                .filter_map(|value| {
                    let handle = Handle::new(value);
                    (interactive(handle) || insert_hatches.contains_key(&handle)).then_some(handle)
                }),
        );
        handles.extend(meshes.iter().filter_map(|set| {
            let handle = set.entity_handle()?;
            let bounds = mesh_interaction_aabb(set)?;
            (bounds[3] >= aabb[0]
                && bounds[0] <= aabb[2]
                && bounds[4] >= aabb[1]
                && bounds[1] <= aabb[3])
                .then_some(handle)
        }));
        handles
    }

    /// Top-level solid handles caught by a rectangular selection box,
    /// past those in `decided` (already caught some other way).
    pub fn mesh_box_hit(
        &self,
        a: iced::Point,
        b: iced::Point,
        crossing: bool,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        decided: Option<&HashSet<Handle>>,
    ) -> Vec<Handle> {
        let meshes = self.interaction_meshes_arc();
        let lookup = self.mesh_pick_lookup(&meshes);
        let boxes = self.mesh_pick_boxes(&meshes);
        let handles: Vec<Handle> = lookup.keys().copied().collect();
        let mut out = Vec::new();
        for handle in handles {
            if decided.is_some_and(|decided| decided.contains(&handle)) {
                continue;
            }
            if matches!(
                self.session.document.get_entity(handle),
                Some(EntityType::Insert(_))
            ) {
                continue;
            }
            let Some(indices) = lookup.get(&handle) else {
                continue;
            };
            let test = |set: &MeshLodSet| {
                set.geometry_lods().first().is_some_and(|mesh| {
                    // A solid clear inside or clear outside the box is told
                    // from the box around its vertices.
                    let told = boxes
                        .get(&(std::ptr::from_ref(mesh) as usize))
                        .and_then(|local| {
                            pick::hit_test::box_hit_from_bounds(
                                a,
                                b,
                                local,
                                set.instance_transform,
                                view_rot,
                                eye,
                                bounds,
                            )
                        });
                    told.unwrap_or_else(|| {
                        !pick::hit_test::mesh_box_hit(
                            a,
                            b,
                            crossing,
                            std::iter::once((handle, mesh, set.instance_transform)),
                            view_rot,
                            eye,
                            bounds,
                        )
                        .is_empty()
                    })
                })
            };
            let mut sets = indices
                .iter()
                .filter_map(|&index| meshes.get(index as usize).map(Arc::as_ref));
            let hit = if crossing {
                sets.any(test)
            } else {
                let mut count = 0;
                sets.all(|set| {
                    count += 1;
                    test(set)
                }) && count > 0
            };
            if hit {
                out.push(handle);
            }
        }
        out
    }

    /// Top-level solid handles caught by a lasso polygon.
    /// Everything a picked path takes, gathered from every kind of geometry the
    /// selection can reach: wires, hatches, hatches inside blocks, meshes and
    /// block meshes, narrowed first to what the path's own bounds can touch.
    ///
    /// `open_fence` distinguishes the two gestures that arrive here. A fence is
    /// a line drawn through the drawing and takes only what it actually cuts; a
    /// polygon closes back on itself and can also take what it encloses, or
    /// merely touches when `crossing`. The lasso and the Fence / WPolygon /
    /// CPolygon keywords both come through this, so they cannot drift apart on
    /// which geometry they remember to look at. (#596)
    #[allow(clippy::too_many_arguments)]
    pub fn path_hit_handles(
        &self,
        poly_pts: &[iced::Point],
        crossing: bool,
        open_fence: bool,
        all_wires: WireSet,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        to_world: impl Fn(iced::Point) -> glam::DVec3,
    ) -> Vec<Handle> {
        let world_aabb = poly_pts.iter().fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |mut aabb, &point| {
                let world = to_world(point);
                aabb[0] = aabb[0].min(world.x);
                aabb[1] = aabb[1].min(world.y);
                aabb[2] = aabb[2].max(world.x);
                aabb[3] = aabb[3].max(world.y);
                aabb
            },
        );
        let screen_rect = poly_pts.iter().fold(
            [
                f32::INFINITY,
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::NEG_INFINITY,
            ],
            |mut rect, point| {
                rect[0] = rect[0].min(point.x);
                rect[1] = rect[1].min(point.y);
                rect[2] = rect[2].max(point.x);
                rect[3] = rect[3].max(point.y);
                rect
            },
        );
        let WireSet { wires, points } = all_wires;
        let area_candidates = self.interaction_box_candidates(
            wires,
            world_aabb,
            screen_rect,
            view_rot,
            eye,
            bounds,
        );
        let candidate_handles = self.interaction_candidate_handles(&area_candidates);
        let wire_hits = if open_fence {
            crate::scene::pick::hit_test::poly_fence_hit(
                poly_pts,
                &area_candidates,
                view_rot,
                eye,
                bounds,
            )
        } else {
            crate::scene::pick::hit_test::poly_hit(
                poly_pts,
                crossing,
                &area_candidates,
                view_rot,
                eye,
                bounds,
            )
        };
        let mut handles: Vec<Handle> = wire_hits
            .into_iter()
            .filter_map(Self::handle_from_wire_name)
            .collect();
        let area = PointArea { aabb: world_aabb, rect: screen_rect, view_rot, eye, bounds };
        handles.extend(points.handles_hit(&area, false, None, |wires| {
            use crate::scene::pick::hit_test::{poly_fence_hit, poly_hit};
            let hits = if open_fence {
                poly_fence_hit(poly_pts, wires, view_rot, eye, bounds)
            } else {
                poly_hit(poly_pts, crossing, wires, view_rot, eye, bounds)
            };
            hits.into_iter().filter_map(Self::handle_from_wire_name).collect()
        }));
        // An open fence has no interior, so the area-based geometry can only be
        // reached by the polygon gestures.
        if !open_fence {
            handles.extend(crate::scene::pick::hit_test::poly_hit_hatch(
                poly_pts,
                crossing,
                &self.visible_hatches_for_click(candidate_handles.as_ref()),
                view_rot,
                eye,
                bounds,
                candidate_handles.as_ref(),
            ));
            handles.extend(crate::scene::pick::hit_test::poly_hit_insert_hatch(
                poly_pts,
                crossing,
                self.insert_hatches_for_click().as_ref(),
                view_rot,
                eye,
                bounds,
                candidate_handles.as_ref(),
            ));
            handles.extend(self.mesh_poly_hit(
                poly_pts,
                crossing,
                view_rot,
                eye,
                bounds,
                candidate_handles.as_ref(),
            ));
            handles.extend(self.block_mesh_poly_hit(
                poly_pts,
                crossing,
                view_rot,
                eye,
                bounds,
                candidate_handles.as_ref(),
            ));
        }
        handles.retain(|&h| self.passes_selection_filter(h) && !self.session.is_reference_only(h));
        handles
    }

    pub fn mesh_poly_hit(
        &self,
        poly: &[iced::Point],
        crossing: bool,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        _candidate_handles: Option<&HashSet<Handle>>,
    ) -> Vec<Handle> {
        let meshes = self.interaction_meshes_arc();
        let lookup = self.mesh_pick_lookup(&meshes);
        let boxes = self.mesh_pick_boxes(&meshes);
        let handles: Vec<Handle> = lookup.keys().copied().collect();
        let mut out = Vec::new();
        for handle in handles {
            if matches!(
                self.session.document.get_entity(handle),
                Some(EntityType::Insert(_))
            ) {
                continue;
            }
            let Some(indices) = lookup.get(&handle) else {
                continue;
            };
            let test = |set: &MeshLodSet| {
                set.geometry_lods().first().is_some_and(|mesh| {
                    // A solid clear of the rectangle around the lasso is told
                    // from the box around its vertices.
                    let missed =
                        boxes
                            .get(&(std::ptr::from_ref(mesh) as usize))
                            .is_some_and(|local| {
                                pick::hit_test::poly_misses_bounds(
                                    poly,
                                    local,
                                    set.instance_transform,
                                    view_rot,
                                    eye,
                                    bounds,
                                )
                            });
                    !missed
                        && !pick::hit_test::mesh_poly_hit(
                            poly,
                            crossing,
                            std::iter::once((handle, mesh, set.instance_transform)),
                            view_rot,
                            eye,
                            bounds,
                        )
                        .is_empty()
                })
            };
            let mut sets = indices
                .iter()
                .filter_map(|&index| meshes.get(index as usize).map(Arc::as_ref));
            let hit = if crossing {
                sets.any(test)
            } else {
                let mut count = 0;
                sets.all(|set| {
                    count += 1;
                    test(set)
                }) && count > 0
            };
            if hit {
                out.push(handle);
            }
        }
        out
    }

    /// Front-most solid under the cursor across BOTH top-level solid meshes
    /// (keyed by their own handle) and block-internal solid instances (keyed
    /// by the parent INSERT). Combining them in one depth-sorted test means a
    /// block in front of a stray solid wins, instead of the solid always
    /// taking priority by virtue of being tried first.
    pub fn solid_click_hit(
        &self,
        cursor: iced::Point,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        candidate_handles: Option<&HashSet<Handle>>,
    ) -> Option<Handle> {
        self.solid_hit(cursor, view_rot, eye, bounds, candidate_handles, false)
    }

    /// Normal object selection for shaded 3D bodies is edge based. This keeps
    /// the broad face interior available to modelling commands without making
    /// it part of ordinary object picking.
    pub fn solid_edge_click_hit(
        &self,
        cursor: iced::Point,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        candidate_handles: Option<&HashSet<Handle>>,
        tolerance_px: f32,
    ) -> Option<Handle> {
        let meshes = self.interaction_meshes_arc();
        pick::hit_test::mesh_edge_click_hit(
            cursor,
            meshes.iter().filter_map(|set| {
                let handle = set.entity_handle()?;
                if candidate_handles.is_some_and(|handles| !handles.contains(&handle)) {
                    return None;
                }
                let (edges, edges_low) = set.outline_edges();
                if edges.is_empty() {
                    return None;
                }
                // An assembly's insert is one candidate with a mesh per part:
                // only the parts under the cursor are searched edge by edge.
                let ([x0, y0, x1, y1], [z0, z1]) = (set.world_aabb, set.z_aabb);
                let part = set
                    .instance_aabb
                    .unwrap_or([x0, y0, z0, x1, y1, z1].map(f64::from));
                let (low, high) = ([part[0], part[1], part[2]], [part[3], part[4], part[5]]);
                if pick::hit_test::box_misses_cursor(
                    low, high, cursor, view_rot, eye, bounds, tolerance_px,
                ) {
                    return None;
                }
                Some((handle, edges, edges_low, set.instance_transform))
            }),
            view_rot,
            eye,
            bounds,
            tolerance_px,
        )
    }

    /// The objects drawn by mesh edges that pass within `reach` of a plan
    /// point, each with its distance: what a click there would find in plan.
    pub fn mesh_edges_near_xy(&self, point: glam::DVec2, reach: f64) -> Vec<(f64, Handle)> {
        self.interaction_meshes_arc()
            .iter()
            .filter_map(|set| {
                let handle = set.entity_handle()?;
                let (edges, edges_low) = set.outline_edges();
                let distance =
                    pick::hit_test::mesh_edge_plan_distance((handle, edges, edges_low, set.instance_transform), point)?;
                (distance <= reach).then_some((distance, handle))
            })
            .collect()
    }

    pub fn solid_edge_hover_hit(
        &self,
        cursor: iced::Point,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        candidate_handles: Option<&HashSet<Handle>>,
        tolerance_px: f32,
    ) -> Option<Handle> {
        self.solid_edge_click_hit(
            cursor,
            view_rot,
            eye,
            bounds,
            candidate_handles,
            tolerance_px,
        )
    }

    /// Every solid under the cursor for selection cycling, in the order normal
    /// selection tries them: those with an edge in the aperture, nearest
    /// first, then with `faces` those whose shaded body is under the cursor,
    /// front-most first. A solid can repeat.
    pub fn solid_hits_all(
        &self,
        cursor: iced::Point,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        candidate_handles: Option<&HashSet<Handle>>,
        tolerance_px: f32,
        faces: bool,
    ) -> Vec<Handle> {
        let meshes = self.interaction_meshes_arc();
        let mut hits = pick::hit_test::mesh_edge_hits_all(
            cursor,
            meshes.iter().filter_map(|set| {
                let handle = set.entity_handle()?;
                if candidate_handles.is_some_and(|handles| !handles.contains(&handle)) {
                    return None;
                }
                let (edges, edges_low) = set.outline_edges();
                (!edges.is_empty()).then_some((handle, edges, edges_low, set.instance_transform))
            }),
            view_rot,
            eye,
            bounds,
            tolerance_px,
        );
        if faces {
            hits.extend(pick::hit_test::mesh_hits_all(
                cursor,
                meshes
                    .iter()
                    .filter_map(|set| Some((set.entity_handle()?, set.as_ref(), 0))),
                view_rot,
                eye,
                bounds,
            ));
        }
        hits
    }

    pub fn solid_click_point_for(
        &self,
        cursor: iced::Point,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        target: Handle,
    ) -> Option<glam::DVec3> {
        let meshes = self.interaction_meshes_arc();
        pick::hit_test::mesh_click_point(
            cursor,
            meshes
                .iter()
                .filter(|set| set.entity_handle() == Some(target))
                .map(|set| (target, set.as_ref(), 0)),
            view_rot,
            eye,
            bounds,
        )
    }

    /// The solid under the cursor and where the pick ray meets it.
    pub fn solid_click_hit_point(
        &self,
        cursor: iced::Point,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
    ) -> Option<(Handle, glam::DVec3)> {
        let meshes = self.interaction_meshes_arc();
        pick::hit_test::mesh_click_handle_point(
            cursor,
            meshes
                .iter()
                .filter_map(|set| Some((set.entity_handle()?, set.as_ref(), 0))),
            view_rot,
            eye,
            bounds,
        )
    }

    pub fn solid_planar_face_normal_at(
        &mut self,
        handle: Handle,
        pick: glam::DVec3,
    ) -> Option<glam::DVec3> {
        self.restore_solid_models(&[handle]);
        let body = self.models.solid_models.get(&handle)?;
        let face = model::solid_model::nearest_planar_face(body, pick.to_array())?;
        model::solid_model::planar_face_normal(body, face).map(glam::DVec3::from_array)
    }

    pub fn view_center_surface_pivot(&self, bounds: iced::Rectangle) -> Option<glam::DVec3> {
        self.surface_pivot_at(
            bounds,
            iced::Point::new(bounds.width * 0.5, bounds.height * 0.5),
        )
    }

    /// The point at the view centre a turn revolves about: on the surface
    /// there, or as deep as the middle one of the objects in view. A drawing
    /// at a real elevation, seen from above, has its target at zero; turning
    /// about that would swing the drawing out of the view.
    pub fn view_center_pivot(&self, bounds: iced::Rectangle) -> Option<glam::DVec3> {
        self.view_center_surface_pivot(bounds)
            .or_else(|| self.view_center_at_object_depth(bounds))
    }

    fn view_center_at_object_depth(&self, bounds: iced::Rectangle) -> Option<glam::DVec3> {
        let camera = self.view_state.camera.borrow().clone();
        let view_proj = camera.view_proj_rte(bounds);
        let eye = camera.eye();
        let gaze = (camera.rotation * glam::Vec3::NEG_Z).as_dvec3();
        let drawn = self.hit_test_wires();
        let concealed = self.hidden_clouds();
        let shown = |wire: &&WireModel| !hidden_clouds::hides(&concealed, wire);
        let on_wires = drawn.wires.iter().filter(shown).filter_map(|wire| {
            let index = wire.points.iter().position(|p| p[0].is_finite())?;
            let [x, y, z] = wire.points[index].map(f64::from);
            let [lx, ly, lz] = wire.points_low.get(index).unwrap_or([0.0; 3]).map(f64::from);
            Some(glam::DVec3::new(x + lx, y + ly, z + lz))
        });
        let points = drawn.points.rows().map(|row| glam::DVec3::from_array(row.location));
        let mut depths: Vec<f64> = on_wires
            .chain(points)
            .filter_map(|place| {
                let from_eye = place - eye;
                let clip = view_proj * from_eye.as_vec3().extend(1.0);
                let in_view = clip.w > 0.0 && clip.x.abs() <= clip.w && clip.y.abs() <= clip.w;
                in_view.then(|| from_eye.dot(gaze))
            })
            .collect();
        if depths.is_empty() {
            return None;
        }
        let middle = depths.len() / 2;
        let (_, depth, _) = depths.select_nth_unstable_by(middle, f64::total_cmp);
        Some(eye + gaze * *depth)
    }

    /// The UCS of the planar solid face under `local` (relative to `bounds`),
    /// Z along the face normal, and the picked point on the face.
    pub fn planar_face_ucs_at(
        &mut self,
        bounds: iced::Rectangle,
        local: iced::Point,
    ) -> Option<(document::tables::Ucs, glam::DVec3)> {
        let camera = self.view_state.camera.borrow();
        let view_rot = camera.view_proj_rte(bounds);
        let eye = camera.eye();
        drop(camera);
        let (handle, pick) = self.solid_click_hit_point(local, view_rot, eye, bounds)?;
        self.restore_solid_models(&[handle]);
        let body = self.models.solid_models.get(&handle)?;
        let face = crate::scene::model::solid_model::nearest_planar_face(body, pick.to_array())?;
        crate::scene::model::solid_model::planar_face_ucs(body, face, pick.to_array())
            .map(|ucs| (ucs, pick))
    }

    /// Outline the planar solid face under `local` (relative to `bounds`), the
    /// face a Dynamic UCS would align to; `None` clears the outline.
    /// The key of the faces [`Self::set_picked_faces`] last outlined.
    pub fn picked_faces_key(&self) -> u64 {
        self.highlights.picked_face_key
    }

    /// Ring the faces a solid edit has picked so far with the selection halo,
    /// until the picks change (`key`) or the command ends (`None`).
    pub fn set_picked_faces(&mut self, key: u64, faces: Option<(Handle, &[u32])>) {
        self.set_picked_parts(key, faces, false);
    }

    /// [`Self::set_picked_faces`] for picks of faces, or of edges (`edges`).
    /// The selection halos of the parts a command picked (object, pick
    /// point, part), under `key`.
    pub fn set_picked_part_points(
        &mut self,
        key: u64,
        parts: &[(Handle, glam::DVec3, crate::scene::sub_select::PartPick)],
    ) {
        self.highlights.picked_face_key = key;
        self.highlights.picked_face_wires = parts
            .iter()
            .flat_map(|&(handle, point, part)| self.part_halo(handle, point, part, WireModel::SELECTED))
            .collect();
        self.bump_hover();
    }

    pub fn set_picked_parts(&mut self, key: u64, parts: Option<(Handle, &[u32])>, edges: bool) {
        self.highlights.picked_face_key = key;
        self.highlights.picked_face_wires = parts
            .and_then(|(handle, parts)| {
                self.restore_solid_models(&[handle]);
                let body = self.models.solid_models.get(&handle)?;
                let name = format!("picked-face:{}", handle.value());
                Some(
                    parts
                        .iter()
                        .flat_map(|&part| {
                            if edges {
                                ocs_solid::model::edge_points(body, part, 48).into_iter().collect()
                            } else {
                                crate::scene::model::solid_model::face_outline(body, part)
                            }
                        })
                        .map(|points| WireModel::halo(&name, points, WireModel::SELECTED))
                        .collect(),
                )
            })
            .unwrap_or_default();
        self.bump_hover();
    }

    /// The halo of the solid part a Ctrl+click would pick (see
    /// [`Self::set_part_hover`]).
    pub fn part_hover_wires(&self) -> &[WireModel] {
        &self.highlights.part_hover_wires
    }

    /// The part [`Self::set_part_hover`] ringed.
    pub fn part_hover(&self) -> Option<(Handle, u32)> {
        self.highlights.part_hover
    }

    /// Ring the part (object, [`Self::sub_part_at`]) a Ctrl+click would pick;
    /// `None` clears it.
    pub fn set_part_hover(&mut self, at: Option<(Handle, u32)>) {
        let epoch = self.epochs.geometry_epoch;
        if at == self.highlights.part_hover && (at.is_none() || epoch == self.highlights.part_hover_epoch) {
            return;
        }
        self.highlights.part_hover_epoch = epoch;
        let wires = at.map_or(Vec::new(), |(handle, key)| self.sub_halo(handle, key));
        self.highlights.part_hover = at;
        self.highlights.part_hover_wires = wires;
        self.bump_hover();
    }

    /// Ring a closed area (its outline) a Ctrl+click would pick.
    pub fn set_boundary_hover(&mut self, outline: &[Vec<[f64; 3]>]) {
        if self.highlights.part_hover.is_some() {
            return;
        }
        let old = &self.highlights.part_hover_wires;
        if outline.is_empty() && old.is_empty() {
            return;
        }
        self.highlights.part_hover_wires = outline
            .iter()
            .filter(|points| points.len() >= 2)
            .map(|points| WireModel::halo("boundary", points.clone(), WireModel::hover()))
            .collect();
        self.bump_hover();
    }

    pub fn set_ducs_face_at(&mut self, at: Option<(iced::Rectangle, iced::Point)>) {
        let face = at.and_then(|(bounds, local)| {
            let camera = self.view_state.camera.borrow();
            let view_rot = camera.view_proj_rte(bounds);
            let eye = camera.eye();
            drop(camera);
            let (handle, pick) = self.solid_click_hit_point(local, view_rot, eye, bounds)?;
            self.restore_solid_models(&[handle]);
            let body = self.models.solid_models.get(&handle)?;
            let face =
                crate::scene::model::solid_model::nearest_planar_face(body, pick.to_array())?;
            Some((handle, face))
        });
        if face == self.highlights.ducs_face {
            return;
        }
        self.highlights.ducs_face = face;
        self.highlights.ducs_face_wires = face
            .and_then(|(handle, face)| {
                let body = self.models.solid_models.get(&handle)?;
                Some(
                    crate::scene::model::solid_model::face_outline(body, face)
                        .into_iter()
                        .map(|points| {
                            let mut wire = WireModel::solid_f64(
                                format!("{}ducs-face:{}", WireModel::HALO_PREFIX, handle.value()),
                                points,
                                WireModel::hover(),
                                false,
                            );
                            wire.set_fixed_screen_width(2.0);
                            wire
                        })
                        .collect(),
                )
            })
            .unwrap_or_default();
        self.bump_hover();
    }

    /// The nearest drawn surface under `local` (relative to `bounds`): a solid
    /// or mesh face, or a wire's shaded triangles (3DFACE, filled SOLID,
    /// thickness walls) — drawings made only of faces must lock too.
    pub fn surface_pivot_at(
        &self,
        bounds: iced::Rectangle,
        local: iced::Point,
    ) -> Option<glam::DVec3> {
        let camera = self.view_state.camera.borrow();
        let view_rot = camera.view_proj_rte(bounds);
        let eye = camera.eye();
        drop(camera);
        let (near, _) = pick::hit_test::pick_ray(local, view_rot, eye, bounds)?;
        let wires = self.interaction_pick_candidates_near(
            self.hit_test_wires(),
            near,
            view_rot,
            eye,
            bounds,
            1.0,
        );
        let meshes = self.interaction_meshes_arc();
        pick::hit_test::surface_click_point(
            local,
            meshes
                .iter()
                .filter_map(|set| Some((set.entity_handle()?, set.as_ref(), 0))),
            &wires,
            view_rot,
            eye,
            bounds,
        )
    }

    /// Hover may use the coarsest cached solid LOD. Click selection keeps the
    /// full-resolution mesh, while rollover only needs a stable parent handle
    /// and must stay within an interactive frame budget.
    pub fn solid_hover_hit(
        &self,
        cursor: iced::Point,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        candidate_handles: Option<&HashSet<Handle>>,
    ) -> Option<Handle> {
        self.solid_hit(cursor, view_rot, eye, bounds, candidate_handles, true)
    }

    fn solid_hit(
        &self,
        cursor: iced::Point,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        _candidate_handles: Option<&HashSet<Handle>>,
        coarse_lod: bool,
    ) -> Option<Handle> {
        // Reuse the renderer's cached top-level and block-instance mesh set.
        let meshes = self.interaction_meshes_arc();
        pick::hit_test::mesh_click_hit(
            cursor,
            meshes.iter().filter_map(|set| {
                let lod = if coarse_lod {
                    set.geometry_lods().len().checked_sub(1)?
                } else {
                    0
                };
                Some((set.entity_handle()?, set.as_ref(), lod))
            }),
            view_rot,
            eye,
            bounds,
        )
    }

    /// Parent INSERT handles whose block-internal solid meshes fall in a
    /// rectangular selection box. A block whose visible body is a solid has
    /// no wires to catch, so box/lasso selection must test its instanced
    /// meshes too. Handles in `decided` are already caught and skipped.
    pub fn block_mesh_box_hit(
        &self,
        a: iced::Point,
        b: iced::Point,
        crossing: bool,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        decided: Option<&HashSet<Handle>>,
    ) -> Vec<Handle> {
        if self.models.block_meshes.is_empty() {
            return Vec::new();
        }
        let meshes = self.interaction_meshes_arc();
        let lookup = self.mesh_pick_lookup(&meshes);
        let boxes = self.mesh_pick_boxes(&meshes);
        // The document is read here, in order; the solids are tested in
        // parallel below. A box across a drawing of 60 000 references
        // leaves thousands of solids on its edge, each tested triangle by
        // triangle (#1872).
        let work: Vec<(Handle, &Vec<u32>)> = lookup
            .iter()
            .filter(|(handle, _)| !decided.is_some_and(|decided| decided.contains(handle)))
            .filter(|(handle, _)| {
                matches!(
                    self.session.document.get_entity(**handle),
                    Some(EntityType::Insert(_))
                )
            })
            .map(|(&handle, indices)| (handle, indices))
            .collect();
        let hit = |&(handle, indices): &(Handle, &Vec<u32>)| {
            let test = |set: &MeshLodSet| {
                set.geometry_lods().first().is_some_and(|mesh| {
                    // A solid clear inside or clear outside the box is told
                    // from the box around its vertices.
                    let told = boxes
                        .get(&(std::ptr::from_ref(mesh) as usize))
                        .and_then(|local| {
                            pick::hit_test::box_hit_from_bounds(
                                a,
                                b,
                                local,
                                set.instance_transform,
                                view_rot,
                                eye,
                                bounds,
                            )
                        });
                    told.unwrap_or_else(|| {
                        !pick::hit_test::mesh_box_hit(
                            a,
                            b,
                            crossing,
                            std::iter::once((handle, mesh, set.instance_transform)),
                            view_rot,
                            eye,
                            bounds,
                        )
                        .is_empty()
                    })
                })
            };
            let mut sets = indices
                .iter()
                .filter_map(|&index| meshes.get(index as usize).map(Arc::as_ref));
            let hit = if crossing {
                sets.any(test)
            } else {
                let mut count = 0;
                sets.all(|set| {
                    count += 1;
                    test(set)
                }) && count > 0
            };
            hit.then_some(handle)
        };
        // The test hooks that count the vertices a selection projects are
        // per thread, so with them the solids are tested on this one.
        #[cfg(any(test, feature = "test-hooks"))]
        let found: Vec<Handle> = work.iter().filter_map(hit).collect();
        #[cfg(not(any(test, feature = "test-hooks")))]
        let found: Vec<Handle> = {
            use crate::par::prelude::*;
            work.par_iter().filter_map(hit).collect()
        };
        found
    }

    /// Parent INSERT handles whose block-internal solid meshes fall in a lasso.
    pub fn block_mesh_poly_hit(
        &self,
        poly: &[iced::Point],
        crossing: bool,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        _candidate_handles: Option<&HashSet<Handle>>,
    ) -> Vec<Handle> {
        if self.models.block_meshes.is_empty() {
            return Vec::new();
        }
        let meshes = self.interaction_meshes_arc();
        let lookup = self.mesh_pick_lookup(&meshes);
        let boxes = self.mesh_pick_boxes(&meshes);
        let handles: Vec<Handle> = lookup.keys().copied().collect();
        let mut out = Vec::new();
        for handle in handles {
            if !matches!(
                self.session.document.get_entity(handle),
                Some(EntityType::Insert(_))
            ) {
                continue;
            }
            let Some(indices) = lookup.get(&handle) else {
                continue;
            };
            let test = |set: &MeshLodSet| {
                set.geometry_lods().first().is_some_and(|mesh| {
                    // A solid clear of the rectangle around the lasso is told
                    // from the box around its vertices.
                    let missed =
                        boxes
                            .get(&(std::ptr::from_ref(mesh) as usize))
                            .is_some_and(|local| {
                                pick::hit_test::poly_misses_bounds(
                                    poly,
                                    local,
                                    set.instance_transform,
                                    view_rot,
                                    eye,
                                    bounds,
                                )
                            });
                    !missed
                        && !pick::hit_test::mesh_poly_hit(
                            poly,
                            crossing,
                            std::iter::once((handle, mesh, set.instance_transform)),
                            view_rot,
                            eye,
                            bounds,
                        )
                        .is_empty()
                })
            };
            let mut sets = indices
                .iter()
                .filter_map(|&index| meshes.get(index as usize).map(Arc::as_ref));
            let hit = if crossing {
                sets.any(test)
            } else {
                let mut count = 0;
                sets.all(|set| {
                    count += 1;
                    test(set)
                }) && count > 0
            };
            if hit {
                out.push(handle);
            }
        }
        out
    }

    /// Whether entity `e` renders as direct content of `block_handle` right now:
    /// visible (not invisible / hidden / on an off-or-frozen layer / frozen
    /// through the viewport) and owned by the block. Shared by the full resident
    /// build and the incremental patch so a changed entity is classified
    /// identically either way.
    fn resident_entity_visible(
        &self,
        e: &EntityType,
        block_handle: Handle,
        frozen_layers: Option<&HashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
    ) -> bool {
        self.resident_entity_visible_for_walk(
            e, block_handle, frozen_layers, annotation_scale_handle, all_visible, self.interaction_layer_walk(),
        )
    }

    fn resident_entity_visible_for_walk(
        &self,
        e: &EntityType,
        block_handle: Handle,
        frozen_layers: Option<&HashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        layer_walk: Option<&HashSet<Handle>>,
    ) -> bool {
        let c = e.common();
        if self
            .tessellation
            .base_exclude
            .borrow()
            .as_ref()
            .is_some_and(|excluded| excluded.contains(&c.handle))
        {
            return false;
        }
        let layer = self.session.document.layers.get(&c.layer);
        if self.display_entity_invisible(c) {
            return false;
        }
        // Session-only Isolate / Hide and interactive replacement previews.
        if self.entity_temporarily_hidden(c.handle) {
            return false;
        }
        // Block/BlockEnd are block-defn sentinels, not drawable geometry.
        if matches!(e, EntityType::Block(_) | EntityType::BlockEnd(_)) {
            return false;
        }
        if (layer
            .map(|l| crate::scene::render_graph::layer_hides_entity(&self.session.document, e, l))
            .unwrap_or(false)
            // Session LAYWALK: in a walked space, layers outside the visible
            // set hide exactly like frozen ones — in memory, for this space only.
            || layer_walk.is_some_and(|walk| layer.is_some_and(|layer| !walk.contains(&layer.handle))))
            && !self.session.is_revealed(c.handle)
        {
            return false;
        }
        if let Some(frozen) = frozen_layers {
            if !frozen.is_empty() {
                if frozen.contains(&c.handle) {
                    return false;
                }
                if let Some(lh) = layer.map(|l| l.handle) {
                    if frozen.contains(&lh) {
                        return false;
                    }
                }
            }
        }
        if crate::scene::annotative::annotative_offscale_for(
            &self.session.document,
            c,
            annotation_scale_handle,
            all_visible,
        ) {
            return false;
        }
        self.belongs_to_visible_block(c.handle, c.owner_handle, block_handle)
    }

    #[allow(clippy::too_many_arguments)]
    fn wires_for_block_culled(
        &self,
        block_handle: Handle,
        view_aabb: Option<[f32; 4]>,
        wpp: Option<f32>,
        frozen_layers: Option<&HashSet<Handle>>,
        anno_scale_override: Option<f32>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        style_viewport: Option<Handle>,
        only: Option<&HashSet<Handle>>,
    ) -> Vec<WireModel> {
        self.block_wires_and_points(
            block_handle,
            view_aabb,
            wpp,
            frozen_layers,
            anno_scale_override,
            annotation_scale_handle,
            all_visible,
            style_viewport,
            only,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn block_wires_and_points<'doc>(
        &'doc self,
        block_handle: Handle,
        view_aabb: Option<[f32; 4]>,
        wpp: Option<f32>,
        // Layers frozen specifically through the requesting viewport.
        // Hidden in addition to the document-level off / frozen flags.
        // `None` skips the per-viewport check (Model-space callers).
        frozen_layers: Option<&HashSet<Handle>>,
        // Paper-space content viewports compute their own annotation
        // scale from `vp_effective_scale`; the Model-space and paper-
        // sheet paths use `self.display_settings.annotation_scale` / 1.0 respectively.
        // `None` selects the default branch on `current_layout`.
        anno_scale_override: Option<f32>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        style_viewport: Option<Handle>,
        // Build only these entities — the same wires a full build would give
        // them, though not in document order — instead of the whole block.
        // View culling is not applied.
        only: Option<&HashSet<Handle>>,
        // Takes the block's plain points as a table; the wires then leave
        // them out.
        points: Option<&mut point_table::PointTable>,
    ) -> Vec<WireModel> {
        use document::objects::ObjectType;

        // Each INSERT tessellated below resolves its block's base point.
        let _owners = block_authoring::DictionaryOwners::publish(&self.session.document);
        // Skip diagnostic clock reads when PERF is disabled.
        let perf = crate::perf::enabled();
        let t_fn = perf.then(iced::time::Instant::now);

        // ── Ensure sort-order index is current ────────────────────────────
        // Replaces the old O(objects) find_map with one rebuild per epoch,
        // after which every wires_for_block call is an O(1) HashMap lookup.
        {
            let needs_rebuild = self
                .caches.sort_cache
                .borrow()
                .as_ref()
                .map(|(e, _)| *e != self.epochs.geometry_epoch)
                .unwrap_or(true);

            if needs_rebuild {
                let mut idx: HashMap<Handle, HashMap<u64, u64>> = HashMap::default();
                for obj in self.session.document.objects.values() {
                    if let ObjectType::SortEntitiesTable(t) = obj {
                        if !t.is_empty() {
                            let map = t
                                .entries()
                                .map(|e| (e.entity_handle.value(), e.sort_handle.value()))
                                .collect();
                            idx.insert(t.block_owner_handle, map);
                        }
                    }
                }
                *self.caches.sort_cache.borrow_mut() = Some((self.epochs.geometry_epoch, idx));
            }
        }

        // Visibility test reused by both paths below — and by the resident
        // incremental patch, so a changed entity is included/excluded exactly as
        // a from-scratch build would (no divergence).
        // Resolve each distinct layer name once for this candidate pass.
        type LayerRef<'a> = Option<&'a document::tables::layer::Layer>;
        let layer_of: RefCell<rustc_hash::FxHashMap<&'doc str, LayerRef<'doc>>> =
            RefCell::new(rustc_hash::FxHashMap::default());
        let layer_for =
            |e: &'doc EntityType| match layer_of.borrow_mut().entry(e.common().layer.as_str()) {
                std::collections::hash_map::Entry::Occupied(hit) => *hit.get(),
                std::collections::hash_map::Entry::Vacant(slot) => {
                    *slot.insert(self.session.document.layers.get(e.common().layer.as_str()))
                }
            };
        let has_temporary_hidden = self.session.visibility.object_isolation.is_active()
            || !self.previews.preview_hidden.is_empty()
            || !self.previews.command_preview_hidden.is_empty()
            || !self.parametrics.hidden_dynamic_dimensions.is_empty()
            || self.session.visibility.mtext_editor_hidden.is_some()
            || self.session.visibility.refedit_hidden.is_some()
            || (self.session.visibility.hide_resolved_notes
                && !self.session.visibility.resolved_notes.is_empty());
        let layer_walk = self.render_space_layer_walk(block_handle, style_viewport);
        let walk_hides = |layer: LayerRef<'doc>| {
            layer_walk.is_some_and(|walk| layer.is_some_and(|layer| !walk.contains(&layer.handle)))
        };
        let base_exclude = self.tessellation.base_exclude.borrow().clone();
        let visibility_ok = |e: &'doc EntityType| {
            let c = e.common();
            if base_exclude.as_ref().is_some_and(|excluded| excluded.contains(&c.handle)) {
                return false;
            }
            if c.invisible && self.display_entity_invisible(c) {
                return false;
            }
            if has_temporary_hidden && self.entity_temporarily_hidden(c.handle) {
                return false;
            }
            if matches!(e, EntityType::Block(_) | EntityType::BlockEnd(_)) {
                return false;
            }
            let layer = layer_for(e);
            if (layer
                .map(|l| {
                    crate::scene::render_graph::layer_hides_entity(&self.session.document, e, l)
                })
                .unwrap_or(false)
                || walk_hides(layer))
                && !self.session.is_revealed(c.handle)
            {
                return false;
            }
            if let Some(frozen) = frozen_layers {
                if !frozen.is_empty() {
                    if frozen.contains(&c.handle) {
                        return false;
                    }
                    if let Some(lh) = layer.map(|l| l.handle) {
                        if frozen.contains(&lh) {
                            return false;
                        }
                    }
                }
            }
            if !all_visible
                && crate::scene::annotative::annotative_offscale_for(
                    &self.session.document,
                    c,
                    annotation_scale_handle,
                    all_visible,
                )
            {
                return false;
            }
            self.belongs_to_visible_block(c.handle, c.owner_handle, block_handle)
        };

        let sort_cache_ms = crate::perf::elapsed_ms(t_fn);
        let t_visible = perf.then(iced::time::Instant::now);
        // Which path the selection took, and how many candidates it looked at.
        // Left uninitialised on purpose: every branch below must set it, and
        // the compiler enforces that. A default here is what made the first
        // version of this diagnostic report a constant.
        let visible_path: &str;
        let mut visible_candidates: usize;
        // PERF-only breakdown for index maintenance and handle resolution.
        let mut visible_index_ms = 0.0f64;
        let mut visible_probe_ms = 0.0f64;
        // PERF-only ablation of the visibility predicate (see the block that
        // fills them). Each is a full pass, so their sum is also how much the
        // diagnostic itself adds to `visible` on a PERF run.
        let mut vis_a_layer_ms = 0.0f64;
        let mut vis_a_hidden_ms = 0.0f64;
        let mut vis_a_invis_ms = 0.0f64;
        let mut vis_a_walk_ms = 0.0f64;
        let mut vis_a_block_ms = 0.0f64;
        let mut vis_a_full_ms = 0.0f64;

        // Phase 2.1 — quadtree-driven candidate selection. When a view
        // AABB exists (Model layout with a settled camera), only iterate
        // entities whose stored WCS bbox intersects the view; unindexable
        // entities (Insert/Viewport) are appended via a small linear scan.
        // Paper space and the first-frame "settle" path fall back to the
        // full doc scan — preserving prior behaviour.
        let mut visible: Vec<&EntityType> = if let Some(only) = only {
            debug_assert!(view_aabb.is_none(), "a restricted build is never culled");
            visible_path = "only";
            visible_candidates = only.len();
            // Same membership as the full-scan / block-index paths below: any
            // entity when no block ownership is known, else direct content of
            // this block by owner handle or, without one, by the block map.
            let members: Vec<&EntityType> = {
                let block_map = self.entity_block_map();
                let any_block = block_handle.is_null() || block_map.is_empty();
                only.iter()
                    .filter_map(|&handle| self.session.document.get_entity(handle))
                    .filter(|entity| {
                        let common = entity.common();
                        any_block
                            || if common.owner_handle.is_null() {
                                block_map.get(&common.handle) == Some(&block_handle)
                            } else {
                                common.owner_handle == block_handle
                            }
                    })
                    .collect()
            };
            members
                .into_iter()
                .filter(|entity| visibility_ok(entity))
                .collect()
        } else if let Some(local_view) = view_aabb {
            visible_path = "quadtree";
            let view_wcs: [f64; 4] = [
                local_view[0] as f64,
                local_view[1] as f64,
                local_view[2] as f64,
                local_view[3] as f64,
            ];
            let (candidates, unbounded): (Vec<Handle>, Vec<Handle>) = {
                let idx = self.entity_index();
                (idx.tree.query_rect(view_wcs), idx.unbounded_handles.clone())
            };
            let mut out: Vec<&EntityType> =
                Vec::with_capacity(candidates.len() + unbounded.len() + 16);
            visible_candidates = candidates.len() + unbounded.len();
            for h in candidates {
                if let Some(e) = self.session.document.get_entity(h) {
                    if visibility_ok(e) {
                        out.push(e);
                    }
                }
            }
            // Unbounded entities — always emit regardless of view, mirroring
            // legacy `entity_aabb`'s UNBOUNDED_AABB sentinel.
            for h in unbounded {
                if let Some(e) = self.session.document.get_entity(h) {
                    if visibility_ok(e) {
                        out.push(e);
                    }
                }
            }
            // Inserts/Viewports/Block/BlockEnd — handled by their own paths
            // (block expansion, viewport rendering); always candidates. Taken
            // from the per-epoch list rather than by walking the document,
            // which preserves document order because the list is built that
            // way.
            {
                let unindexable = self.unindexable_handles();
                visible_candidates += unindexable.1.len();
                for &h in &unindexable.1 {
                    if let Some(e) = self.session.document.get_entity(h) {
                        if visibility_ok(e) {
                            out.push(e);
                        }
                    }
                }
            }
            out
        } else if block_handle.is_null() || self.entity_block_map().is_empty() {
            // Either every entity qualifies, or the drawing declares no block
            // contents anywhere and `belongs_to_visible_block` turns permissive
            // — the legacy-DXF case. Both need the full walk, and both must
            // keep document order, which is draw order for the wire pass.
            visible_path = "full-scan";
            visible_candidates = self.session.document.entity_count();
            self.session.document
                .entities()
                .filter(|e| visibility_ok(e))
                .collect()
        } else {
            // The per-epoch index preserves document order for each block.
            visible_path = "block-index";
            // Time index maintenance separately from the candidate loop.
            let t_members = perf.then(iced::time::Instant::now);
            let members = self.block_members();
            visible_index_ms = crate::perf::elapsed_ms(t_members);
            let (_, by_block) = &*members;
            let claimed = by_block
                .get(&block_handle)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            visible_candidates = claimed.len();
            let mut out: Vec<&EntityType> = Vec::with_capacity(claimed.len());
            for &handle in claimed {
                if let Some(entity) = self.session.document.get_entity(handle) {
                    if visibility_ok(entity) {
                        out.push(entity);
                    }
                }
            }
            if perf {
                // PERF-only lower bound for warm handle resolution.
                let t_probe = iced::time::Instant::now();
                let mut resolved = 0usize;
                for &handle in claimed {
                    if self.session.document.get_entity(handle).is_some() {
                        resolved += 1;
                    }
                }
                std::hint::black_box(resolved);
                visible_probe_ms = t_probe.elapsed().as_secs_f64() * 1000.0;

                // Which part of the predicate owns the rest of `visible`.
                //
                // Behind its own variable, not plain `PERF=1`: these are six
                // extra passes over every candidate, and they run INSIDE the
                // `visible` region, so leaving them on inflates `visible` and
                // `wires-build` (measured: 2406 ms → 4389 ms) and makes a
                // PERF run incomparable with any other.
                //
                // Timing each call individually cannot answer this either: at
                // ~1.3 µs per entity the two `Instant::now()` reads cost more
                // than the work and report themselves (tried; the two halves
                // came back equal to 3 digits and `visible` went 350 ms →
                // 4650 ms). So each component gets ONE timer over the whole
                // list, and its cost is that run minus `visible_probe`.
                //
                // Read them as WARM figures. They run after the main loop has
                // already touched every entity, so they exclude the cold-miss
                // cost that dominates the real pass: `full` here is ~149 ms
                // against ~650 ms for the same work done first. Do not
                // conclude from a small `full` that the predicate is cheap.
                let ablate = |f: &dyn Fn(&'doc EntityType) -> bool| {
                    let t = iced::time::Instant::now();
                    let mut n = 0usize;
                    for &handle in claimed {
                        if let Some(e) = self.session.document.get_entity(handle) {
                            n += f(e) as usize;
                        }
                    }
                    std::hint::black_box(n);
                    t.elapsed().as_secs_f64() * 1000.0
                };
                if std::env::var_os("OCS_PERF_ABLATE").is_some() {
                    vis_a_layer_ms = ablate(&|e| layer_for(e).is_some());
                    vis_a_hidden_ms =
                        ablate(&|e| self.entity_temporarily_hidden(e.common().handle));
                    vis_a_invis_ms = ablate(&|e| self.display_entity_invisible(e.common()));
                    // Note this resolves the layer itself, so its figure
                    // includes `layer`; subtract to get the walk test alone.
                    vis_a_walk_ms = ablate(&|e| walk_hides(layer_for(e)));
                    vis_a_block_ms = ablate(&|e| {
                        let c = e.common();
                        self.belongs_to_visible_block(c.handle, c.owner_handle, block_handle)
                    });
                    vis_a_full_ms = ablate(&|e| visibility_ok(e));
                }
            }
            out
        };

        let visible_ms = crate::perf::elapsed_ms(t_visible);
        let visible_count = visible.len();

        // Tessellate in parallel across all available CPU cores.
        use crate::par::prelude::*;
        let doc = &self.session.document;
        // Selection / hover highlight is NOT baked into tessellation. It is
        // applied per frame in the GPU xray overlay pass from the live
        // selection set (`Scene::selected` ∪ hover). Keeping `sel` empty here
        // makes the wire cache selection-independent, so picking an entity
        // bumps only `selection_generation` (cheap overlay refresh) instead of
        // `geometry_epoch` (a full model re-tessellation).
        let empty_sel: HashSet<Handle> = HashSet::default();
        let sel: &HashSet<Handle> = &empty_sel;
        // A paper-space content viewport renders MODEL block entities while
        // the user is sitting in a paper layout — that path expects
        // `world_offset` subtraction even though `current_layout != "Model"`.
        // Decide based on the block being tessellated, not the layout.
        let is_model_block = block_handle == self.model_space_block_handle();
        // The sheet's own viewports are drawn by which one is active.
        let avp = if is_model_block {
            self.model_style_viewport(style_viewport)
        } else {
            style_viewport.or(self.session.active_viewport)
        };
        // The reference-only designation set drives the wire stamp; captured
        // as a shared ref like `doc`/`sel` so the rayon workers can read it.
        let marks = self.session.visibility.marks();
        let fades = self.display_options();
        let bg = self.current_bg();
        let anno = self.effective_anno(anno_scale_override);
        // Content shown inside a paper-space viewport carries a scale override
        // or the PSLTSCALE factor; only there do complex linetypes ignore the
        // annotation scale.
        let paper = self.viewport_lt_for(anno_scale_override);
        let paper = paper.as_ref();
        let t_blk = perf.then(iced::time::Instant::now);
        // A first paper-space grip can be the first query at this sheet's
        // scale. Match the patch path: a sheet with only linework and
        // viewport borders does not need the model's block definitions.
        let needs_blocks =
            is_model_block || visible.iter().any(|e| self.tessellation_needs_cache(e));
        let blk_cache = needs_blocks.then(|| {
            self.block_cache_arc_for(annotation_scale_handle, all_visible, style_viewport)
        });
        let blk_ms = crate::perf::elapsed_ms(t_blk);
        let blk_ref = blk_cache.as_deref();
        if let Some(points) = points {
            let tessellate = |e: &EntityType| {
                tessellate_entity_in(
                    doc,
                    sel,
                    avp,
                    bg,
                    anno,
                    annotation_scale_handle,
                    e,
                    blk_ref,
                    None,
                    None,
                    paper,
                    marks,
                    fades,
                )
            };
            *points = point_table::PointPacker::new(self, &tessellate, bg, avp).build(&visible);
            if !points.is_empty() {
                visible.retain(|e| {
                    !matches!(e, EntityType::Point(_)) || !points.contains(&e.common().handle)
                });
            }
        }
        // Per-entity tessellation memo. Same classify/tessellate logic, two
        // SEPARATE stores so they can't thrash each other:
        //   * culled path (`view_aabb == Some`) → `tess_memo`, guard keyed on the
        //     per-view cull params (zoom/tol, frustum, entered viewport);
        //   * resident path (`view_aabb == None`, no per-view cull, Model block) →
        //     the camera-INDEPENDENT `resident_tess_memo`, guard keyed only on
        //     anno / bg. This is the set the main GPU render holds
        //     (`model_tile_wires_arc`), so memoizing it makes a single-entity edit
        //     re-tessellate just the changed entity instead of the whole model.
        // Frozen-layer / anno-override viewport paths bypass (their params would
        // thrash a shared memo). Hit-test also passes `view_aabb == None` but is
        // not the Model block, so it never lands on the resident branch.
        // An empty vp-frozen set and an anno override are memo-compatible: the
        // guard hash below mixes anno/bg, so a param change invalidates rather
        // than corrupts. Only a NON-empty frozen set (entity subset changes)
        // bypasses the memo.
        let frozen_empty = frozen_layers.map(|f| f.is_empty()).unwrap_or(true);
        let base_ok = is_model_block && frozen_empty && !self.tessellation.off_plan.get();
        let resident = base_ok && view_aabb.is_none() && resident_memo_enabled();
        let memo_active = base_ok && (view_aabb.is_some() || resident);
        if memo_active {
            self.drop_memos_for_moved_depths();
        }
        // Reported in one line below. `tess_ms` / `memo_misses` are assigned by
        // both branches; the rest exist only on the memo path and stay zero.
        let mut classify_ms = 0.0f64;
        let mut hits_ms = 0.0f64;
        let tess_ms;
        let mut materialize_ms = 0.0f64;
        let mut memo_hits = 0usize;
        let memo_misses;
        // Two consecutive identical resident builds both missed every entry,
        // which a stable guard cannot explain — the memo is being cleared
        // between them. Report the guard and the inputs that can move it.
        let mut guard_dbg = 0u64;
        let mut guard_was_stale = false;
        let t_build = perf.then(iced::time::Instant::now);
        let mut wires: Vec<WireModel> = if memo_active {
            // Invalidate when any baked display input changes.
            let guard = tess_memo_guard(
                view_aabb,
                anno,
                annotation_scale_handle,
                all_visible,
                self.key_bg(bg),
                avp,
            ) ^ if self.constraint_shading_active() {
                0xC057_A705_0000_0001
            } else {
                0
            };
            let (memo_cell, guard_cell, atlas_cell, complex_lt_cell) = if resident {
                (
                    &self.tessellation.resident_tess_memo,
                    &self.tessellation.resident_tess_guard,
                    &self.tessellation.resident_tess_atlas,
                    &self.tessellation.resident_tess_complex_lt,
                )
            } else {
                (
                    &self.tessellation.tess_memo,
                    &self.tessellation.tess_memo_guard,
                    &self.tessellation.tess_memo_atlas,
                    &self.tessellation.tess_memo_complex_lt,
                )
            };
            guard_dbg = guard;
            guard_was_stale = guard_cell.get() != guard;
            if guard_was_stale {
                // The resident memo keeps what the change cannot reach: a
                // switch between Model and a layout moves the background and
                // the annotation scale, and dropping every run made each
                // first layout open re-tessellate the whole drawing.
                let parts = tess_memo_guard_parts(
                    view_aabb,
                    anno,
                    annotation_scale_handle,
                    all_visible,
                    self.key_bg(bg),
                    avp,
                    self.constraint_shading_active(),
                );
                let mut previous = if resident {
                    self.tessellation.resident_tess_guard_parts.get()
                } else {
                    None
                };
                if let Some(current) = previous.filter(|previous| resident && previous.2 != parts.2) {
                    previous = Some(self.swap_resident_memo_for_bg(parts.2, current));
                } else if resident && previous.is_none() && memo_cell.borrow().is_empty() {
                    // Nothing live: an open that drew the sheets on a worker
                    // parked the memo of the model they show. Model's first
                    // build starts from it instead of every entity.
                    previous = self.adopt_parked_memo(parts.2);
                }
                match previous {
                    Some(previous) if previous.0 == parts.0 => {
                        if previous.1 != parts.1 {
                            self.drop_memo_runs_of_annotation(&mut memo_cell.borrow_mut());
                        }
                        if previous.2 != parts.2 {
                            let document = &self.session.document;
                            let mut memo = memo_cell.borrow_mut();
                            memo.retain(|handle, run| {
                                document
                                    .get_entity(*handle)
                                    .is_some_and(|entity| !bakes_background(document, entity))
                                    && self.resolve_memo_run(run).is_some_and(|hit| {
                                        hit.wires().iter().all(|wire| !wire_bakes_background(wire))
                                    })
                            });
                        }
                    }
                    _ => memo_cell.borrow_mut().clear(),
                }
                if resident {
                    self.tessellation.resident_tess_guard_parts.set(Some(parts));
                }
                guard_cell.set(guard);
            }
            drop_stale_text(self, &mut memo_cell.borrow_mut(), atlas_cell);
            drop_stale_complex_lt(self, &mut memo_cell.borrow_mut(), complex_lt_cell);
            // Classify (serial, cheap): reuse memoized Arcs, collect misses.
            let t_classify = perf.then(iced::time::Instant::now);
            let mut hit_arcs: Vec<MemoHit> = Vec::new();
            let mut misses: Vec<&EntityType> = Vec::new();
            {
                let memo = memo_cell.borrow();
                let mut unresolved = 0usize;
                for e in &visible {
                    let h = e.common().handle;
                    let run = memo.get(&h);
                    match run.and_then(|run| self.resolve_memo_run(run)) {
                        Some(hit) => hit_arcs.push(hit),
                        None => {
                            unresolved += run.is_some() as usize;
                            misses.push(*e)
                        }
                    }
                }
                if perf && unresolved > 0 {
                    crate::perf_record!("[perf] memo-unresolved {unresolved} of {}", memo.len());
                }
            }
            classify_ms = crate::perf::elapsed_ms(t_classify);
            memo_hits = hit_arcs.len();
            memo_misses = misses.len();
            // Materialize hits + tessellate misses, both in parallel.
            let t_hits = perf.then(iced::time::Instant::now);
            let hit_wires: Vec<WireModel> = hit_arcs
                .par_iter()
                .flat_map_iter(|hit| hit.wires().iter().cloned())
                .collect();
            hits_ms = crate::perf::elapsed_ms(t_hits);
            // Walked builds may read the raw run memo, but may not back it
            // with their filtered assembly. Store any new runs as owned.
            let is_building_resident = resident
                && layer_walk.is_none()
                && self.tessellation.building_resident_set.get();
            let mut out = hit_wires;
            if is_building_resident {
                // A site plan can be a hundred references with a million
                // lines in them: they must not share one chunk, which one
                // core then works through alone (11 s, #5862).
                let miss_chunk = (misses.len() / 64).clamp(1, 256);
                struct MissChunk {
                    wires: Vec<WireModel>,
                    handles: Vec<Handle>,
                    solid_ranges: Vec<(Handle, usize, usize)>,
                }
                let t_tess_miss = perf.then(iced::time::Instant::now);
                // While a drawing opens: the block definitions came before,
                // the packing follows.
                let progress = self.tessellation.open_progress.borrow().clone();
                let done = std::sync::atomic::AtomicUsize::new(0);
                let advance = |count: usize| {
                    if let Some(progress) = &progress {
                        let done = done.fetch_add(count, Ordering::Relaxed) + count;
                        progress((300 + done * 250 / misses.len()) as u16);
                    }
                };
                let chunks: Vec<MissChunk> = misses
                    .par_chunks(miss_chunk)
                    .map(|chunk| {
                        let mut wires = Vec::with_capacity(chunk.len());
                        let mut handles = Vec::with_capacity(chunk.len());
                        let mut solid_ranges = Vec::new();
                        for &e in chunk {
                            let h = e.common().handle;
                            let w = tessellate_entity_in(
                                doc,
                                sel,
                                avp,
                                bg,
                                anno,
                                annotation_scale_handle,
                                e,
                                blk_ref,
                                view_aabb,
                                wpp,
                                paper,
                                marks,
                                fades,
                            );
                            if Self::is_solid_shell_entity(e) {
                                let start = wires.len();
                                wires.extend(w);
                                let end = wires.len();
                                solid_ranges.push((h, start, end));
                            } else {
                                wires.extend(w);
                            }
                            handles.push(h);
                        }
                        advance(chunk.len());
                        MissChunk {
                            wires,
                            handles,
                            solid_ranges,
                        }
                    })
                    .collect();
                tess_ms = crate::perf::elapsed_ms(t_tess_miss);
                let t_materialize = perf.then(iced::time::Instant::now);
                let total_new_wires: usize = chunks.iter().map(|c| c.wires.len()).sum();
                // The assembled set is retained and patched in place. Leave
                // room for small edits so the first append doesn't relocate
                // every resident wire on the UI thread.
                const RESIDENT_APPEND_ROOM: usize = 256;
                if !out.is_empty() || total_new_wires != 0 {
                    out.reserve_exact(total_new_wires + RESIDENT_APPEND_ROOM);
                }
                {
                    let mut memo = memo_cell.borrow_mut();
                    memo.reserve(misses.len());
                    for chunk in chunks {
                        let base = out.len();
                        out.extend(chunk.wires);
                        for (h, start, end) in chunk.solid_ranges {
                            self.attach_solid_snaps(h, &mut out[base + start..base + end]);
                        }
                        for h in chunk.handles {
                            // The resident set built from `out` becomes the
                            // memo's backing: no second copy (#1542, #1698).
                            memo.insert(h, MemoRun::Pending);
                        }
                    }
                }
                materialize_ms = crate::perf::elapsed_ms(t_materialize);
            } else {
                let t_tess_miss = perf.then(iced::time::Instant::now);
                let miss_pairs: Vec<(Handle, bool, Vec<WireModel>)> = misses
                    .par_iter()
                    .map(|&e| {
                        let w = tessellate_entity_in(
                            doc,
                            sel,
                            avp,
                            bg,
                            anno,
                            annotation_scale_handle,
                            e,
                            blk_ref,
                            view_aabb,
                            wpp,
                            paper,
                            marks,
                            fades,
                        );
                        (e.common().handle, Self::is_solid_shell_entity(e), w)
                    })
                    .collect();
                tess_ms = crate::perf::elapsed_ms(t_tess_miss);
                // Materialize new wires while the memo retains their shared source.
                let t_materialize = perf.then(iced::time::Instant::now);
                let total_new_wires: usize = miss_pairs.iter().map(|(_, _, w)| w.len()).sum();
                out.reserve(total_new_wires);
                {
                    let mut memo = memo_cell.borrow_mut();
                    memo.reserve(miss_pairs.len());
                    for (h, is_solid, mut wires) in miss_pairs {
                        // Enrich solid shells with B-rep vertex snaps before the memo/assembly split.
                        if is_solid {
                            self.attach_solid_snaps(h, &mut wires);
                        }
                        let a = Arc::new(wires);
                        out.extend(a.iter().cloned());
                        memo.insert(h, MemoRun::Owned(a));
                    }
                }
                materialize_ms = crate::perf::elapsed_ms(t_materialize);
            }
            out
        } else {
            let t_tess_all = perf.then(iced::time::Instant::now);
            let out: Vec<WireModel> = visible
                .into_par_iter()
                .flat_map(|e| {
                    tessellate_entity_in(
                        doc,
                        sel,
                        avp,
                        bg,
                        anno,
                        annotation_scale_handle,
                        e,
                        blk_ref,
                        view_aabb,
                        wpp,
                        paper,
                        marks,
                        fades,
                    )
                })
                .collect();
            tess_ms = crate::perf::elapsed_ms(t_tess_all);
            memo_misses = visible_count;
            out
        };

        // Normal Wireframe renders the persisted entity wires, whereas shaded
        // and 3D Wireframe modes render the temporary sectioned mesh. Replace
        // only the displayed wire run with one tessellated from that same
        // temporary body so every visual style shows the identical live cut.
        if let Some(section) = self.active_live_section(block_handle) {
            let handles: Vec<Handle> = self.models.meshes.keys().copied().collect();
            let mut replaced_names: HashSet<String> = HashSet::default();
            let mut replacements: Vec<WireModel> = Vec::new();
            for handle in handles {
                if only.is_some_and(|only| !only.contains(&handle)) {
                    continue;
                }
                let Some(source) = self.session.document.get_entity(handle) else {
                    continue;
                };
                if !visibility_ok(source) {
                    continue;
                }
                let replacement = match self.sectioned_wire_entity(handle, &section) {
                    Ok(Some(entity)) => Some(tessellate_entity_in(
                        doc,
                        sel,
                        avp,
                        bg,
                        anno,
                        annotation_scale_handle,
                        &entity,
                        blk_ref,
                        view_aabb,
                        wpp,
                        paper,
                        marks,
                        fades,
                    )),
                    Ok(None) => Some(Vec::new()),
                    Err(()) => None,
                };
                let Some(replacement) = replacement else {
                    continue;
                };
                replaced_names.insert(handle.value().to_string());
                replacements.extend(replacement);
            }
            if !replaced_names.is_empty() {
                wires.retain(|wire| !replaced_names.contains(wire.name.as_str()));
                wires.extend(replacements);
            }
        }
        let build_ms = crate::perf::elapsed_ms(t_build);

        // Resolve display colours for the live background. Memo hits were
        // built under whatever background was current then, misses under this
        // one; the pass recomputes both from their recorded raw colour, so a
        // mixed set lands in the same place either way.
        let t_colors = perf.then(iced::time::Instant::now);
        crate::scene::view::render::resolve_colors_for_bg(&mut wires, bg);
        self.shade_constraint_wires(block_handle, &mut wires);
        let colors_ms = crate::perf::elapsed_ms(t_colors);

        // Apply draw order via the cached index (O(1) block lookup).
        let t_sort = perf.then(iced::time::Instant::now);
        let mut sorted = false;
        {
            let cache = self.caches.sort_cache.borrow();
            if let Some((_, ref idx)) = *cache {
                if let Some(sort_map) = idx.get(&block_handle) {
                    sorted = true;
                    // Parse each handle once while preserving stable draw order.
                    wires.sort_by_cached_key(|w| {
                        let key = Self::handle_from_wire_name(&w.name)
                            .map(|h| h.value())
                            .unwrap_or(u64::MAX);
                        // Entities absent from the table sort by their own
                        // handle — the same key space the table's sort handles
                        // live in — so reordered and untouched entities interleave
                        // correctly instead of all collapsing to one constant.
                        sort_map.get(&key).copied().unwrap_or(key)
                    });
                }
            }
        }
        if perf {
            crate::perf_record!(
                "[perf] wires-build total={:.1}ms sort_cache={:.1} visible={:.1} blk_cache={:.1} colors={:.1} \
build={:.1} [classify={:.1} hits={:.1} tess={:.1} materialize={:.1}] sort={:.1}({}) \
entities={} memo_hit={} memo_miss={} wires={} memo={} visible_path={} candidates={} \
guard={:016x} guard_stale={} avp={} anno={:.4} anno_h={} all_vis={} sdf_gen={} \
vis_index={:.1} visible_probe={:.1} \
vis_a[layer={:.1} hidden={:.1} invis={:.1} walk={:.1} block={:.1} full={:.1}]",
                crate::perf::elapsed_ms(t_fn),
                sort_cache_ms,
                visible_ms,
                blk_ms,
                colors_ms,
                build_ms,
                classify_ms,
                hits_ms,
                tess_ms,
                materialize_ms,
                crate::perf::elapsed_ms(t_sort),
                if sorted { "applied" } else { "skipped" },
                visible_count,
                memo_hits,
                memo_misses,
                wires.len(),
                if memo_active { "on" } else { "off" },
                visible_path,
                visible_candidates,
                guard_dbg,
                guard_was_stale,
                avp.map(|h| h.value()).unwrap_or(0),
                anno,
                annotation_scale_handle.map(|h| h.value()).unwrap_or(0),
                all_visible,
                crate::scene::text::sdf_atlas::generation(),
                visible_index_ms,
                visible_probe_ms,
                vis_a_layer_ms,
                vis_a_hidden_ms,
                vis_a_invis_ms,
                vis_a_walk_ms,
                vis_a_block_ms,
                vis_a_full_ms,
            );
        }
        wires
    }

    /// Unindexable entity handles in document order, cached per geometry epoch.
    fn unindexable_handles(&self) -> std::cell::Ref<'_, (u64, Vec<Handle>)> {
        {
            let cache = self.caches.unindexable_cache.borrow();
            if cache
                .as_ref()
                .is_some_and(|(epoch, _)| *epoch == self.epochs.geometry_epoch)
            {
                drop(cache);
                return std::cell::Ref::map(self.caches.unindexable_cache.borrow(), |c| {
                    c.as_ref().unwrap()
                });
            }
        }
        let handles: Vec<Handle> = self
            .session.document
            .entities()
            .filter(|entity| is_unindexable_entity(entity))
            .map(|entity| entity.common().handle)
            .collect();
        *self.caches.unindexable_cache.borrow_mut() = Some((self.epochs.geometry_epoch, handles));
        std::cell::Ref::map(self.caches.unindexable_cache.borrow(), |c| c.as_ref().unwrap())
    }

    /// Resolve block membership once per geometry epoch. A single addition is
    /// appended safely; any other delta rebuilds the document-ordered index.
    fn block_members(&self) -> std::cell::Ref<'_, BlockMembers> {
        let mut cached_epoch = None;
        {
            let cache = self.caches.block_members_cache.borrow();
            if let Some((epoch, _)) = cache.as_ref() {
                if *epoch == self.epochs.geometry_epoch {
                    drop(cache);
                    return std::cell::Ref::map(self.caches.block_members_cache.borrow(), |c| {
                        c.as_ref().unwrap()
                    });
                }
                cached_epoch = Some(*epoch);
            }
        }

        if let Some(since) = cached_epoch {
            // A few objects added, edited or removed: an addition goes at the
            // end of its block's list (the order a new object draws in), an
            // edit that kept its block changes nothing, and a removal leaves
            // the lists. Anything else walks every object again.
            let deltas = self
                .replay_since(since)
                .filter(|deltas| deltas.len() <= ENTITY_BLOCK_MAP_PATCH_LIMIT);
            if let Some(deltas) = deltas {
                // Resolve owners before touching the cache: both lookups
                // borrow, and `entity_block_map` is its own `RefCell`.
                let owner_of = |handle: Handle| {
                    self.session.document.get_entity(handle).and_then(|entity| {
                        let owner = entity.common().owner_handle;
                        if !owner.is_null() {
                            Some(owner)
                        } else {
                            self.entity_block_map().get(&handle).copied()
                        }
                    })
                };
                let owners: Vec<(Handle, ChangeKind, Option<Handle>)> = deltas
                    .iter()
                    .map(|&(handle, kind)| (handle, kind, owner_of(handle)))
                    .collect();
                let mut cache = self.caches.block_members_cache.borrow_mut();
                if let Some((epoch, members)) = cache.as_mut() {
                    let removed: HashSet<Handle> = owners
                        .iter()
                        .filter(|(_, kind, owner)| *kind == ChangeKind::Removed && owner.is_none())
                        .map(|(handle, _, _)| *handle)
                        .collect();
                    let kept_block = owners.iter().all(|(handle, kind, owner)| match (kind, owner) {
                        (ChangeKind::Modified, Some(owner)) => {
                            members.get(owner).is_some_and(|list| list.contains(handle))
                        }
                        (ChangeKind::Modified, None) => false,
                        // Only a new object goes last: one brought back (an
                        // undone erase) keeps its old place in the drawing,
                        // which the full walk gives it.
                        (ChangeKind::Added, Some(owner)) => members
                            .get(owner)
                            .is_none_or(|list| list.iter().all(|other| other.value() < handle.value())),
                        _ => true,
                    });
                    if kept_block {
                        if !removed.is_empty() {
                            for list in members.values_mut() {
                                list.retain(|handle| !removed.contains(handle));
                            }
                        }
                        for (handle, kind, owner) in &owners {
                            if let (ChangeKind::Added, Some(owner)) = (kind, owner) {
                                let list = members.entry(*owner).or_default();
                                if !list.contains(handle) {
                                    list.push(*handle);
                                }
                            }
                        }
                        *epoch = self.epochs.geometry_epoch;
                        drop(cache);
                        return std::cell::Ref::map(self.caches.block_members_cache.borrow(), |c| {
                            c.as_ref().unwrap()
                        });
                    }
                }
            }
        }
        let mut members: HashMap<Handle, Vec<Handle>> = HashMap::default();
        {
            let map = self.entity_block_map();
            for entity in self.session.document.entities() {
                let common = entity.common();
                let owner = common.owner_handle;
                if !owner.is_null() {
                    members.entry(owner).or_default().push(common.handle);
                } else if let Some(&block) = map.get(&common.handle) {
                    members.entry(block).or_default().push(common.handle);
                }
            }
        }
        *self.caches.block_members_cache.borrow_mut() = Some((self.epochs.geometry_epoch, members));
        std::cell::Ref::map(self.caches.block_members_cache.borrow(), |c| c.as_ref().unwrap())
    }

    /// Whether the entity is direct content of this block.
    fn belongs_to_visible_block(
        &self,
        entity_handle: Handle,
        owner_handle: Handle,
        block_handle: Handle,
    ) -> bool {
        if block_handle.is_null() {
            return true;
        }
        if owner_handle == block_handle {
            return true;
        }
        if !owner_handle.is_null() {
            return false;
        }

        // owner_handle is null (common in DXF files that omit group code 330).
        // Use the current layout's entity_handles as the authoritative list when
        // available — this prevents block-definition geometry from leaking into
        // the viewport even when owner handles are missing.
        if let Some(br) = self
            .session.document
            .block_records
            .iter()
            .find(|br| br.handle == block_handle)
        {
            if !br.entity_handles.is_empty() {
                return br.entity_handles.contains(&entity_handle);
            }
        }

        // P: epoch-cached reverse map replaces O(B) block_records scan.
        let map = self.entity_block_map();
        if let Some(&owner) = map.get(&entity_handle) {
            return owner == block_handle;
        }
        // Map miss. Permissive only when NO BlockRecord enumerated its
        // entity_handles — that's a legacy DXF that omits 330 group codes
        // everywhere, where dropping unknown-owner entities would empty
        // model space. When at least one block did enumerate, the file is
        // capable of declaring ownership, so an unknown-owner entity is
        // an orphan (typically a block-defn entity whose owner was lost on
        // round-trip) and must not leak into the queried block.
        if map.is_empty() {
            return true;
        }
        false
    }

    /// Build (and epoch-cache) a reverse map: entity_handle → block_record_handle,
    /// covering every entity explicitly listed in a block_record's entity_handles.
    fn entity_block_map(&self) -> std::cell::Ref<'_, HashMap<Handle, Handle>> {
        let cached_epoch = {
            let cache = self.caches.entity_block_map_cache.borrow();
            match *cache {
                Some((epoch, _)) if epoch == self.epochs.geometry_epoch => {
                    drop(cache);
                    return std::cell::Ref::map(self.caches.entity_block_map_cache.borrow(), |c| {
                        &c.as_ref().unwrap().1
                    });
                }
                Some((epoch, _)) => Some(epoch),
                None => None,
            }
        };
        // A few objects changed: look each up in the definition that owns it
        // instead of walking every definition's list again (~25 ms on a large
        // drawing for each edit made on a sheet).
        if let Some(changes) = cached_epoch
            .and_then(|epoch| self.replay_since(epoch))
            .filter(|changes| changes.len() <= ENTITY_BLOCK_MAP_PATCH_LIMIT)
        {
            let document = &self.session.document;
            let mut entries: Vec<(Handle, Option<Handle>)> = Vec::with_capacity(changes.len());
            let patched = changes.iter().all(|&(handle, _)| {
                let Some(entity) = document.get_entity(handle) else {
                    entries.push((handle, None));
                    return true;
                };
                let owner = entity.common().owner_handle;
                if owner.is_null() {
                    return false;
                }
                match document.block_records.iter().find(|record| record.handle == owner) {
                    Some(record) if record.entity_handles.contains(&handle) => {
                        entries.push((handle, Some(owner)));
                        true
                    }
                    // Listed by no definition, or by another than its owner:
                    // only the full walk answers that as before.
                    _ => false,
                }
            });
            if patched {
                let mut cache = self.caches.entity_block_map_cache.borrow_mut();
                if let Some((epoch, map)) = cache.as_mut() {
                    for (handle, owner) in entries {
                        match owner {
                            Some(owner) => map.insert(handle, owner),
                            None => map.remove(&handle),
                        };
                    }
                    *epoch = self.epochs.geometry_epoch;
                    drop(cache);
                    return std::cell::Ref::map(self.caches.entity_block_map_cache.borrow(), |c| {
                        &c.as_ref().unwrap().1
                    });
                }
            }
        }
        let mut map: HashMap<Handle, Handle> = HashMap::default();
        for br in self.session.document.block_records.iter() {
            for &eh in &br.entity_handles {
                map.insert(eh, br.handle);
            }
        }
        *self.caches.entity_block_map_cache.borrow_mut() = Some((self.epochs.geometry_epoch, map));
        std::cell::Ref::map(self.caches.entity_block_map_cache.borrow(), |c| {
            &c.as_ref().unwrap().1
        })
    }

    /// Whether the annotation scale changes how an object that is not
    /// annotative is drawn: a civil object, or one shown with graphics of a
    /// plugin that follow the scale.
    fn scale_reaches_plain_object(&self, entity: &EntityType) -> bool {
        civil_follows_annotation_scale(entity)
            || self
                .session
                .visibility
                .attached_graphics
                .follows_scale_with(entity.common().handle)
    }

    fn entity_dependency_signature(&self, entity: &EntityType) -> u64 {
        self.entity_dependency_signature_with(
            entity,
            &render_graph::entity_block_uses(&self.session.document, entity, 1.0),
            &normalize_name(&entity.common().layer),
        )
    }

    /// `block_uses` must be exactly what `entity_block_uses` returns for this
    /// entity, and `normalized_layer` the uppercased common layer. The rebuild
    /// passes what its roots loop already collected instead of recomputing
    /// them for every entity a second time. The hash feeds only in-memory
    /// cache-invalidation comparisons, so the hasher choice is free.
    fn entity_dependency_signature_with(
        &self,
        entity: &EntityType,
        block_uses: &[render_graph::BlockUse],
        normalized_layer: &str,
    ) -> u64 {
        // Streaming twin of `normalize_name(name).hash(hasher)`: same
        // upper-case rule as the document crate's `normalize_name`, written
        // char-by-char so no String is allocated per name (linetypes,
        // styles and block names were allocated per entity per rebuild).
        // Signature values differ from the allocating form; signatures are
        // only equality-compared in-session and every producer switches
        // together, so the partition is unchanged.
        fn hash_normalized(hasher: &mut rustc_hash::FxHasher, name: &str) {
            use std::hash::Hasher as _;
            fn upper_case(c: char) -> char {
                let mut upper = c.to_uppercase();
                match (upper.next(), upper.next()) {
                    (Some(u), None) if c.is_ascii() || !u.is_ascii() => u,
                    _ => c,
                }
            }
            let mut buf = [0u8; 4];
            for ch in name.chars() {
                hasher.write(upper_case(ch).encode_utf8(&mut buf).as_bytes());
            }
            hasher.write_u8(0xff);
        }
        let mut hasher = rustc_hash::FxHasher::default();
        let common = entity.common();
        common.handle.hash(&mut hasher);
        common.owner_handle.hash(&mut hasher);
        normalized_layer.hash(&mut hasher);
        hash_normalized(&mut hasher, &common.linetype);

        let category = match entity {
            EntityType::Point(_) => 1_u8,
            EntityType::Text(_)
            | EntityType::MText(_)
            | EntityType::AttributeDefinition(_)
            | EntityType::AttributeEntity(_)
            | EntityType::Dimension(_)
            | EntityType::Leader(_)
            | EntityType::Tolerance(_)
            | EntityType::MultiLeader(_)
            | EntityType::Table(_)
            | EntityType::Shape(_) => 2,
            EntityType::Hatch(_) => 3,
            EntityType::Insert(insert) if !insert.attributes.is_empty() => 4,
            EntityType::Wipeout(_) => 5,
            _ => 0,
        };
        category.hash(&mut hasher);
        crate::scene::annotative::is_annotative(&self.session.document, entity).hash(&mut hasher);
        self.scale_reaches_plain_object(entity).hash(&mut hasher);

        for block_use in block_uses {
            block_use.block.hash(&mut hasher);
            hash_normalized(&mut hasher, &block_use.insert.block_name);
            block_use.role.hash(&mut hasher);
            block_use.scale_policy.hash(&mut hasher);
            block_use.active.hash(&mut hasher);
        }

        match entity {
            EntityType::Text(text) => hash_normalized(&mut hasher, &text.style),
            EntityType::MText(text) => hash_normalized(&mut hasher, &text.style),
            EntityType::AttributeDefinition(attribute) => {
                hash_normalized(&mut hasher, &attribute.text_style)
            }
            EntityType::AttributeEntity(attribute) => {
                hash_normalized(&mut hasher, &attribute.text_style)
            }
            EntityType::Insert(insert) => {
                for attribute in &insert.attributes {
                    hash_normalized(&mut hasher, &attribute.common.layer);
                    hash_normalized(&mut hasher, &attribute.text_style);
                }
            }
            EntityType::Dimension(dimension) => {
                hash_normalized(&mut hasher, &dimension.base().style_name)
            }
            EntityType::Leader(leader) => hash_normalized(&mut hasher, &leader.dimension_style),
            EntityType::Tolerance(tolerance) => {
                hash_normalized(&mut hasher, &tolerance.dimension_style_name)
            }
            EntityType::Table(table) => {
                table.table_style_handle.hash(&mut hasher);
                for row in &table.rows {
                    row.style
                        .as_ref()
                        .and_then(|style| style.text_style_handle)
                        .hash(&mut hasher);
                    for cell in &row.cells {
                        cell.style
                            .as_ref()
                            .and_then(|style| style.text_style_handle)
                            .hash(&mut hasher);
                        for content in &cell.contents {
                            content.text_style_handle.hash(&mut hasher);
                        }
                    }
                }
            }
            EntityType::MultiLeader(leader) => {
                leader.style_handle.hash(&mut hasher);
                leader.text_style_handle.hash(&mut hasher);
                leader.context.text_style_handle.hash(&mut hasher);
            }
            EntityType::MLine(line) => line.style_handle.hash(&mut hasher),
            _ => {}
        }
        hasher.finish()
    }

    fn refresh_dependency_index_for_changes(&self, changes: &[(Handle, ChangeKind)]) {
        self.note_dependency_changes(changes);
    }

    /// Keep the dependency index through an edit of ordinary drawn objects:
    /// those changed are noted as dirty and answer every dependency query
    /// until the next rebuild (re-tessellating a recently edited object more
    /// than needed, never fewer). Dropping the index on each edit made the
    /// next layer or style change rebuild it, 600 ms on 500k objects.
    /// Anything that can move the block graph or a wipeout host (a block
    /// member, a reference, a wipeout) still drops it.
    pub(crate) fn note_dependency_changes(&self, changes: &[(Handle, ChangeKind)]) {
        let mut cache = self.caches.dependency_index_cache.borrow_mut();
        let Some(index) = cache.as_ref() else {
            return;
        };
        let document = &self.session.document;
        let layout_blocks = self.session.layout_block_handles();
        let mut dirty = Vec::new();
        for &(handle, kind) in changes {
            if matches!(kind, ChangeKind::Removed) {
                // Stale entries of a removed object only name a handle
                // that is gone.
                continue;
            }
            let Some(entity) = document.get_entity(handle) else {
                continue;
            };
            if matches!(kind, ChangeKind::Modified)
                && index.signatures.get(&handle).copied() == Some(self.entity_dependency_signature(entity))
            {
                continue;
            }
            let owner = entity.common().owner_handle;
            let top_level = owner.is_null() || layout_blocks.contains(&owner);
            let plain = !matches!(entity, EntityType::Wipeout(_))
                && render_graph::entity_block_uses(document, entity, 1.0).is_empty();
            if !(top_level && plain) {
                cache.take();
                drop(cache);
                self.caches.dependency_dirty.borrow_mut().clear();
                return;
            }
            dirty.push(handle);
        }
        self.caches.dependency_dirty.borrow_mut().extend(dirty);
    }

    /// `targets` with the objects edited since the index was built, which
    /// it may not list under their current names, as far as `reached` holds
    /// for them now.
    fn with_dirty_dependencies<'a>(
        &'a self,
        mut targets: DependencyTargets,
        mut reached: impl FnMut(&'a EntityType) -> bool,
    ) -> DependencyTargets {
        let dirty = self.caches.dependency_dirty.borrow();
        for &handle in dirty.iter() {
            if self.session.document.get_entity(handle).is_some_and(&mut reached) {
                targets.insert_own(handle);
            }
        }
        targets
    }

    /// doc(hidden) public only so `benches/dependency_index_rebuild.rs` can
    /// time the real production rebuild that follows an edit-dropped cache.
    #[doc(hidden)]
    pub fn dependency_index_rebuild_for_bench(&self) -> (usize, usize, usize) {
        let index = self.rebuild_dependency_index();
        (
            index.layers.len(),
            index.text_styles.len(),
            index.block_roots.values().map(|roots| roots.len()).sum(),
        )
    }

    /// The full dependency index and a REFEDIT tile must partition
    /// annotative content identically, including symbols in nested blocks.
    fn annotation_wire_dependency<'a>(
        &'a self,
        entity: &'a EntityType,
        block_member: bool,
        defines_complex: bool,
        complex_linetypes: &mut HashMap<&'a str, bool>,
    ) -> (AnnotationWires, bool) {
        // A complex linetype bakes the annotation scale into its wires, so
        // changing the scale has to re-tessellate it like annotative content.
        let mut is_complex = |name| {
            *complex_linetypes.entry(name).or_insert_with(|| {
                crate::catalog::linetypes::resolve_complex_lt(&self.session.document, name).is_some()
            })
        };
        let lt_name = view::render::linetype_name_for_viewport(&self.session.document, entity, None);
        let complex_linetype = is_complex(lt_name);
        // An MLINE draws its elements' linetypes, read off its style; a style
        // without elements draws two ByLayer lines.
        let complex_mline = defines_complex
            && match entity {
                EntityType::MLine(mline) => {
                    let layer = mline.common.layer.as_str();
                    match crate::entities::mline::resolved_mline_style(mline, &self.session.document)
                        .filter(|style| !style.elements.is_empty())
                    {
                        Some(style) => style.elements.iter().any(|element| {
                            is_complex(crate::entities::mline::element_linetype_name(
                                &self.session.document,
                                layer,
                                &element.linetype,
                                None,
                            ))
                        }),
                        None => is_complex(crate::entities::mline::element_linetype_name(
                            &self.session.document,
                            layer,
                            "ByLayer",
                            None,
                        )),
                    }
                }
                _ => false,
            };
        // A hatch has wires only while object snaps reach its strokes.
        let hatch = matches!(entity, EntityType::Hatch(_)) && !self.display_settings.display_options.hatch_osnap;
        let annotative = (!hatch && crate::scene::annotative::is_annotative(&self.session.document, entity))
            || matches!(entity, EntityType::Insert(insert)
                if crate::scene::annotative::block_is_annotative(&self.session.document, &insert.block_name));
        // A civil object rebuilt from its record sizes its markers and
        // labels by the current annotation scale (#5112).
        // So does an object whose attached graphics follow the scale (#6054).
        let civil = self.scale_reaches_plain_object(entity);
        let scale = if complex_mline || annotative || civil {
            AnnotationWires::Whole
        } else if !complex_linetype {
            AnnotationWires::None
        } else if block_member && cache::block_cache::linetype_follows_path(entity) {
            // Only the walks need to be drawn again at the view's scale.
            AnnotationWires::WalksOnly
        } else {
            AnnotationWires::Whole
        };
        (scale, complex_linetype)
    }

    /// Resolve just the roots in the assembled Model tile. The faded XREFs
    /// already belong to the overlay, so their definitions (usually almost
    /// the entire drawing) need neither a walk nor a new dependency index.
    fn refedit_overlay_roots(&self, roots: HashSet<Handle>) -> HashSet<Handle> {
        let doc = &self.session.document;
        let defines_complex = crate::catalog::linetypes::defines_complex_lt(doc);
        let mut complex = HashMap::default();
        let locked = |layer: &str| doc.layers.get(layer).is_some_and(|layer| layer.is_locked());
        let mut plain_blocks = HashSet::default();
        let mut seen = HashSet::default();
        let mut pending = Vec::new();
        let mut overlay = HashSet::default();
        'root: for root in roots {
            pending.clear();
            seen.clear();
            pending.push(root);
            while let Some(handle) = pending.pop() {
                let Some(entity) = doc.get_entity(handle) else { continue };
                if locked(&entity.common().layer)
                    || matches!(entity, EntityType::Insert(i) if i.attributes.iter().any(|a| locked(&a.common.layer)))
                    || self.annotation_wire_dependency(entity, handle != root, defines_complex, &mut complex).0
                        == AnnotationWires::Whole
                {
                    overlay.insert(root);
                    continue 'root;
                }
                for usage in render_graph::entity_block_uses(doc, entity, 1.0) {
                    let Some(record) = doc.block_records.get(&usage.insert.block_name) else { continue };
                    if record.flags.is_xref || record.flags.is_xref_overlay {
                        overlay.insert(root);
                        continue 'root;
                    }
                    if !plain_blocks.contains(&record.handle) && seen.insert(record.handle) {
                        pending.extend(record.entity_handles.iter().copied());
                    }
                }
            }
            // A complete walk also proves every visited definition plain.
            // A partial walk, including one through a cycle, proves no such thing.
            plain_blocks.extend(seen.drain());
        }
        overlay
    }

    fn rebuild_dependency_index(&self) -> SceneDependencyIndex {
        self.caches.dependency_dirty.borrow_mut().clear();
        let mut layout_blocks: HashSet<Handle> = self
            .session.document
            .objects
            .values()
            .filter_map(|object| match object {
                document::objects::ObjectType::Layout(layout) if !layout.block_record.is_null() => {
                    Some(layout.block_record)
                }
                _ => None,
            })
            .collect();
        // DWG imports may have model/paper block records without matching
        // Layout objects. They still own directly rendered entities, so their
        // layer dependencies must resolve to those entity handles.
        layout_blocks.extend(self.session.document.block_records.iter().filter_map(|record| {
            let name = normalize_name(&record.name);
            (name.starts_with("*MODEL_SPACE") || name.starts_with("*PAPER_SPACE"))
                .then_some(record.handle)
        }));
        let block_names: HashMap<Handle, String> = self
            .session.document
            .block_records
            .iter()
            .map(|record| (record.handle, normalize_name(&record.name)))
            .collect();
        let membership: HashMap<Handle, Handle> = self
            .session.document
            .block_records
            .iter()
            .flat_map(|record| {
                record
                    .entity_handles
                    .iter()
                    .copied()
                    .map(move |handle| (handle, record.handle))
            })
            .collect();
        let text_style_names: HashMap<Handle, String> = self
            .session.document
            .text_styles
            .iter()
            .map(|style| (style.handle, style.name.clone()))
            .collect();
        let linetype_names: HashMap<Handle, String> = self
            .session.document
            .line_types
            .iter()
            .map(|lt| (lt.handle, lt.name.clone()))
            .collect();

        // The block editor draws the objects of the block it has open by
        // themselves, as a layout draws its own. They are drawn through the
        // references to that block as well, which keep its definition.
        let edited_block = self.block_edit.block_edit_block;
        let mut roots: HashMap<String, HashSet<Handle>> = HashMap::default();
        let mut parents: HashMap<String, HashSet<String>> = HashMap::default();
        let mut block_uses_of: HashMap<Handle, Vec<render_graph::BlockUse>> = HashMap::default();
        for entity in self.session.document.entities() {
            let common = entity.common();
            let owner = if common.owner_handle.is_null() {
                membership
                    .get(&common.handle)
                    .copied()
                    .unwrap_or(Handle::NULL)
            } else {
                common.owner_handle
            };
            let block_uses = render_graph::entity_block_uses(&self.session.document, entity, 1.0);
            for block_use in &block_uses {
                let target = normalize_name(&block_use.insert.block_name);
                if target.is_empty() {
                    continue;
                }
                if owner.is_null() || layout_blocks.contains(&owner) {
                    roots.entry(target).or_default().insert(common.handle);
                    continue;
                }
                if edited_block == Some(owner) {
                    roots.entry(target.clone()).or_default().insert(common.handle);
                }
                if let Some(parent) = block_names.get(&owner) {
                    parents.entry(target).or_default().insert(parent.clone());
                }
            }
            if !block_uses.is_empty() {
                block_uses_of.insert(common.handle, block_uses);
            }
        }
        // Propagate root users through nested block references.
        // Fixed-point form is cycle-safe and block graphs are normally shallow.
        let mut changed = true;
        while changed {
            changed = false;
            for (child, parent_names) in &parents {
                let inherited: Vec<Handle> = parent_names
                    .iter()
                    .flat_map(|parent| roots.get(parent).into_iter().flatten().copied())
                    .collect();
                let entry = roots.entry(child.clone()).or_default();
                let before = entry.len();
                entry.extend(inherited);
                changed |= entry.len() != before;
            }
        }

        let mut index = SceneDependencyIndex::default();
        index.signatures.reserve(self.session.document.entity_count());
        let mut normalized_layers: HashMap<&str, String> = HashMap::default();
        let mut complex_linetypes: HashMap<&str, bool> = HashMap::default();
        let defines_complex = crate::catalog::linetypes::defines_complex_lt(&self.session.document);
        for entity in self.session.document.entities() {
            let common = entity.common();
            let owner = if common.owner_handle.is_null() {
                membership
                    .get(&common.handle)
                    .copied()
                    .unwrap_or(Handle::NULL)
            } else {
                common.owner_handle
            };
            let inside_block = !owner.is_null() && !layout_blocks.contains(&owner);
            let render_handles = if inside_block {
                let block_roots = block_names.get(&owner).and_then(|name| roots.get(name));
                if edited_block == Some(owner) {
                    RenderHandles::EditedBlock(common.handle, block_roots)
                } else {
                    RenderHandles::Block(block_roots)
                }
            } else {
                RenderHandles::SelfOnly(common.handle)
            };
            if matches!(entity, EntityType::Wipeout(_)) {
                match &render_handles {
                    RenderHandles::SelfOnly(handle) => {
                        index.wipeout_hosts.insert(*handle);
                    }
                    RenderHandles::Block(Some(roots)) => {
                        index.wipeout_hosts.extend(roots.iter().copied());
                    }
                    RenderHandles::Block(None) => {}
                    RenderHandles::EditedBlock(handle, roots) => {
                        index.wipeout_hosts.insert(*handle);
                        index
                            .wipeout_hosts
                            .extend(roots.iter().flat_map(|roots| roots.iter().copied()));
                    }
                }
            }
            let block_uses = block_uses_of
                .get(&common.handle)
                .map(|uses| uses.as_slice())
                .unwrap_or(&[]);
            // Layers repeat across the document; memoize the uppercased key
            // instead of allocating it once per entity.
            let normalized_layer = normalized_layers
                .entry(common.layer.as_str())
                .or_insert_with(|| normalize_name(&common.layer));
            index.signatures.insert(
                common.handle,
                self.entity_dependency_signature_with(entity, block_uses, normalized_layer),
            );
            if matches!(entity, EntityType::Point(_)) {
                render_handles.extend_into(&mut index.points, common.handle);
            }
            if matches!(
                entity,
                EntityType::Text(_)
                    | EntityType::MText(_)
                    | EntityType::AttributeDefinition(_)
                    | EntityType::AttributeEntity(_)
                    | EntityType::Dimension(_)
                    | EntityType::Leader(_)
                    | EntityType::Tolerance(_)
                    | EntityType::MultiLeader(_)
                    | EntityType::Table(_)
                    | EntityType::Shape(_)
            ) || matches!(entity, EntityType::Insert(insert) if !insert.attributes.is_empty())
            {
                render_handles.extend_into(&mut index.text_geometry, common.handle);
            }
            let (scale, complex_linetype) = self.annotation_wire_dependency(
                entity,
                matches!(render_handles, RenderHandles::Block(_)),
                defines_complex,
                &mut complex_linetypes,
            );
            if scale != AnnotationWires::None || matches!(entity, EntityType::Hatch(_)) {
                render_handles.extend_into(&mut index.annotation_geometry, common.handle);
            }
            if scale != AnnotationWires::None {
                render_handles.extend_into(&mut index.annotation_wires, common.handle);
                // What a multileader draws through a block is not indexed by
                // the block's members, so one with a block may hold a walk.
                let annotation_only = !complex_linetype
                    && match entity {
                        EntityType::Text(_)
                        | EntityType::MText(_)
                        | EntityType::AttributeDefinition(_)
                        | EntityType::AttributeEntity(_)
                        | EntityType::Insert(_)
                        | EntityType::Dimension(_)
                        | EntityType::Leader(_)
                        | EntityType::Tolerance(_) => true,
                        EntityType::MultiLeader(leader) => leader.context.block_content_handle.is_none(),
                        _ => false,
                    };
                if !annotation_only {
                    render_handles.extend_into(&mut index.linetype_wires, common.handle);
                }
                if scale == AnnotationWires::Whole {
                    render_handles.extend_into(&mut index.annotation_whole_wires, common.handle);
                }
            }
            // The raw-name probe avoids a normalized-name allocation per
            // entity; a miss still inserts under the normalized key, so
            // case-variant names keep resolving to the same entry.
            let add = |map: &mut HashMap<String, DependencyTargets>, name: &str| {
                let target = match map.get_mut(name) {
                    Some(target) => target,
                    None => map.entry(normalize_name(name)).or_default(),
                };
                render_handles.extend_into(target, common.handle);
            };
            let add_handle = |map: &mut HashMap<Handle, DependencyTargets>,
                              handle: Option<Handle>| {
                let Some(handle) = handle.filter(|handle| !handle.is_null()) else {
                    return;
                };
                let target = map.entry(handle).or_default();
                render_handles.extend_into(target, common.handle);
            };
            let is_direct_linetype = |name: &str| {
                !name.is_empty()
                    && !name.eq_ignore_ascii_case("bylayer")
                    && !name.eq_ignore_ascii_case("byblock")
            };
            add(&mut index.layers, &common.layer);
            // A reference or dimension on a layer turned off stays drawn
            // through its block, minus its layer-0 members: an off toggle
            // must re-expand it, not reuse its memo (#5351).
            if matches!(entity, EntityType::Insert(_) | EntityType::Dimension(_)) {
                if let RenderHandles::SelfOnly(handle) | RenderHandles::EditedBlock(handle, _) =
                    render_handles
                {
                    if let Some(target) = index.layers.get_mut(&normalize_name(&common.layer)) {
                        target.block_users.insert(handle);
                    }
                }
            }
            if is_direct_linetype(&common.linetype) {
                add(&mut index.linetypes, &common.linetype);
            }
            match entity {
                EntityType::Text(text) => add(&mut index.text_styles, &text.style),
                EntityType::MText(text) => add(&mut index.text_styles, &text.style),
                EntityType::AttributeDefinition(attribute) => {
                    add(&mut index.text_styles, &attribute.text_style)
                }
                EntityType::AttributeEntity(attribute) => {
                    add(&mut index.text_styles, &attribute.text_style)
                }
                EntityType::Insert(insert) => {
                    for attribute in &insert.attributes {
                        let target = index.layers.entry(normalize_name(&attribute.common.layer)).or_default();
                        render_handles.extend_into(target, common.handle);
                        if !attribute.common.layer.eq_ignore_ascii_case(&common.layer) {
                            // Turning off the attribute layer can leave the
                            // INSERT itself visible with new wire geometry.
                            if let RenderHandles::SelfOnly(handle)
                            | RenderHandles::EditedBlock(handle, _) = render_handles
                            {
                                target.block_users.insert(handle);
                            }
                        }
                        if is_direct_linetype(&attribute.common.linetype) {
                            add(&mut index.linetypes, &attribute.common.linetype);
                        }
                        add(&mut index.text_styles, &attribute.text_style);
                    }
                }
                EntityType::Dimension(dimension) => {
                    add(&mut index.dim_styles, &dimension.base().style_name);
                    if let Some(style) = self.session.document.dim_styles.get(&dimension.base().style_name)
                    {
                        add(&mut index.text_styles, &style.dimtxsty);
                        for lt_handle in [
                            style.dimltex_handle,
                            style.dimltex1_handle,
                            style.dimltex2_handle,
                        ] {
                            if let Some(name) = linetype_names.get(&lt_handle) {
                                add(&mut index.linetypes, name);
                            }
                        }
                    }
                }
                EntityType::Leader(leader) => {
                    add(&mut index.dim_styles, &leader.dimension_style);
                    if let Some(style) = self.session.document.dim_styles.get(&leader.dimension_style) {
                        add(&mut index.text_styles, &style.dimtxsty);
                    }
                }
                EntityType::Tolerance(tolerance) => {
                    add(&mut index.dim_styles, &tolerance.dimension_style_name);
                    if let Some(style) = self
                        .session.document
                        .dim_styles
                        .get(&tolerance.dimension_style_name)
                    {
                        add(&mut index.text_styles, &style.dimtxsty);
                    }
                }
                EntityType::Table(table) => {
                    add_handle(&mut index.object_styles, table.table_style_handle);
                    if let Some(ObjectType::TableStyle(style)) = table
                        .table_style_handle
                        .and_then(|handle| self.session.document.objects.get(&handle))
                    {
                        for row in [
                            &style.data_row_style,
                            &style.header_row_style,
                            &style.title_row_style,
                        ] {
                            add(&mut index.text_styles, &row.text_style_name);
                        }
                    }
                    for row in &table.rows {
                        if let Some(style) = &row.style {
                            if let Some(name) = style
                                .text_style_handle
                                .and_then(|handle| text_style_names.get(&handle))
                            {
                                add(&mut index.text_styles, name);
                            }
                            for border in [
                                &style.top_border,
                                &style.right_border,
                                &style.bottom_border,
                                &style.left_border,
                            ]
                            .into_iter()
                            .chain(style.additional_borders.iter().map(|(_, border)| border))
                            {
                                if let Some(name) = border
                                    .line_type_handle
                                    .and_then(|handle| linetype_names.get(&handle))
                                {
                                    add(&mut index.linetypes, name);
                                }
                            }
                        }
                        for cell in &row.cells {
                            if let Some(style) = &cell.style {
                                if let Some(name) = style
                                    .text_style_handle
                                    .and_then(|handle| text_style_names.get(&handle))
                                {
                                    add(&mut index.text_styles, name);
                                }
                                for border in [
                                    &style.top_border,
                                    &style.right_border,
                                    &style.bottom_border,
                                    &style.left_border,
                                ]
                                .into_iter()
                                .chain(style.additional_borders.iter().map(|(_, border)| border))
                                {
                                    if let Some(name) = border
                                        .line_type_handle
                                        .and_then(|handle| linetype_names.get(&handle))
                                    {
                                        add(&mut index.linetypes, name);
                                    }
                                }
                            }
                            for content in &cell.contents {
                                if let Some(name) = content
                                    .text_style_handle
                                    .and_then(|handle| text_style_names.get(&handle))
                                {
                                    add(&mut index.text_styles, name);
                                }
                            }
                        }
                    }
                }
                EntityType::MultiLeader(leader) => {
                    add_handle(&mut index.object_styles, leader.style_handle);
                    for handle in [leader.text_style_handle, leader.context.text_style_handle] {
                        if let Some(name) = handle.and_then(|handle| text_style_names.get(&handle))
                        {
                            add(&mut index.text_styles, name);
                        }
                    }
                    for handle in
                        [leader.line_type_handle].into_iter().chain(
                            leader.context.leader_roots.iter().flat_map(|root| {
                                root.lines.iter().map(|line| line.line_type_handle)
                            }),
                        )
                    {
                        if let Some(name) = handle.and_then(|handle| linetype_names.get(&handle)) {
                            add(&mut index.linetypes, name);
                        }
                    }
                    if let Some(ObjectType::MultiLeaderStyle(style)) = leader
                        .style_handle
                        .and_then(|handle| self.session.document.objects.get(&handle))
                    {
                        if let Some(name) = style
                            .text_style_handle
                            .and_then(|handle| text_style_names.get(&handle))
                        {
                            add(&mut index.text_styles, name);
                        }
                        if let Some(name) = style
                            .line_type_handle
                            .and_then(|handle| linetype_names.get(&handle))
                        {
                            add(&mut index.linetypes, name);
                        }
                    }
                }
                EntityType::MLine(line) => {
                    add_handle(&mut index.object_styles, line.style_handle);
                    if let Some(style) =
                        crate::entities::mline::resolved_mline_style(line, &self.session.document)
                    {
                        for element in &style.elements {
                            if is_direct_linetype(&element.linetype) {
                                add(&mut index.linetypes, &element.linetype);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        index.block_roots = roots;
        index
    }

    /// What a viewport freezing `frozen` hides of the shared base set: the
    /// objects on its frozen layers (and frozen objects), and among them the
    /// references whose blocks hold members on those layers, which the view
    /// draws filtered from its own set. `None` while there is no dependency
    /// index to say (it is not rebuilt for this).
    ///
    /// `restyled` are layers the viewport overrides (colour, linetype, ...):
    /// everything they reach is hidden from the base too, and redrawn from
    /// the view's own set with its overrides.
    pub(crate) fn frozen_view_hidden(
        &self,
        frozen: &HashSet<Handle>,
        restyled: &[Handle],
    ) -> Option<(Arc<rustc_hash::FxHashSet<Handle>>, Arc<rustc_hash::FxHashSet<Handle>>, u64)> {
        let index = self.caches.dependency_index_cache.borrow().clone()?;
        let restyled_sig = restyled
            .iter()
            .fold(0u64, |sig, handle| sig ^ handle.value().wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let sig = (Self::frozen_layers_sig(frozen) ^ restyled_sig.rotate_left(31)) | 1;
        {
            let cache = self.caches.frozen_view_hidden.borrow();
            if let Some((of, hidden, changed)) = cache.get(&sig) {
                if of.ptr_eq(&Arc::downgrade(&index)) {
                    return Some((Arc::clone(hidden), Arc::clone(changed), sig));
                }
            }
        }
        let document = &self.session.document;
        let mut hidden: rustc_hash::FxHashSet<Handle> = rustc_hash::FxHashSet::default();
        let mut changed: rustc_hash::FxHashSet<Handle> = rustc_hash::FxHashSet::default();
        for &handle in frozen {
            match document.layers.iter().find(|layer| layer.handle == handle) {
                Some(layer) => {
                    if let Some(target) = index.layers.get(&normalize_name(&layer.name)) {
                        hidden.extend(target.renders());
                        changed.extend(target.block_users.iter().copied());
                    }
                }
                None => {
                    hidden.insert(handle);
                }
            }
        }
        for &handle in restyled {
            if let Some(layer) = document.layers.iter().find(|layer| layer.handle == handle) {
                if let Some(target) = index.layers.get(&normalize_name(&layer.name)) {
                    hidden.extend(target.renders());
                    changed.extend(target.renders());
                }
            }
        }
        let (hidden, changed) = (Arc::new(hidden), Arc::new(changed));
        let mut cache = self.caches.frozen_view_hidden.borrow_mut();
        if cache.len() > 64 {
            cache.clear();
        }
        cache.insert(sig, (Arc::downgrade(&index), Arc::clone(&hidden), Arc::clone(&changed)));
        Some((hidden, changed, sig))
    }

    /// A name nothing in the drawing carries (a layer or linetype just made)
    /// is answered without the index: building it for every new layer cost an
    /// import of 65,000 objects 80 ms each time.
    fn dependency_targets(&self, kind: DependencyKind, names: &[String]) -> DependencyTargets {
        let document = &self.session.document;
        let wanted: HashSet<String> = names.iter().map(|name| normalize_name(name)).collect();
        let mut known: HashMap<&str, bool> = HashMap::default();
        let carried = document.entities().any(|entity| kind.may_name(entity, &wanted, &mut known));
        if self.caches.dependency_index_cache.borrow().is_none() {
            if !carried {
                return DependencyTargets::default();
            }
            *self.caches.dependency_index_cache.borrow_mut() =
                Some(Arc::new(self.rebuild_dependency_index()));
        }
        let cache = self.caches.dependency_index_cache.borrow();
        let index = cache.as_ref().unwrap();
        let map = match kind {
            DependencyKind::Layer => &index.layers,
            DependencyKind::Linetype => &index.linetypes,
            DependencyKind::TextStyle => &index.text_styles,
            DependencyKind::DimStyle => &index.dim_styles,
        };
        let mut combined = DependencyTargets::default();
        for name in &wanted {
            let Some(target) = map.get(name) else {
                continue;
            };
            combined.extend_from(target);
        }
        drop(cache);
        if !carried {
            return combined;
        }
        // What an object places can carry the name as well.
        self.with_dirty_dependencies(combined, |entity| {
            kind.may_name(entity, &wanted, &mut known)
                || !render_graph::entity_block_uses(document, entity, 1.0).is_empty()
        })
    }

    fn invalidate_dependency_targets(&mut self, targets: DependencyTargets) {
        if !targets.has_renders() {
            return;
        }
        // Rebuild only the definitions holding a changed member (and their
        // ancestors), as a lock change does. Moving the block epoch rebuilt
        // all of them — 5,600 definitions, ~200 ms per viewport — for a
        // colour change on one layer.
        self.mark_layer_block_dependencies_dirty(&targets);
        let sources: Vec<Handle> = targets.sources().collect();
        self.recolor_meshes_for_handles(&sources);
        let changes: Vec<(Handle, ChangeKind)> = targets
            .renders()
            .map(|handle| (handle, ChangeKind::Modified))
            .collect();
        self.bump_entities_restyled(&changes);
    }

    /// Off/freeze toggle on `names`, nothing else changed. Visibility gates an
    /// entity before it is tessellated, so entities carrying these layers keep
    /// their tessellation memo and only leave or re-enter the resident set;
    /// block users re-expand, since their definitions bake the children's
    /// visibility. Nothing is recoloured.
    pub fn invalidate_layer_visibility(&mut self, names: &[String]) {
        // Turning a layer off or freezing it removes its entities from the
        // interactive scene as well as from rendering. Drop any entities that
        // were already selected before the visibility change, otherwise a
        // subsequent MOVE/ERASE/etc. could still modify invisible geometry.
        let block = self.interaction_block_handle();
        let frozen: Option<HashSet<Handle>> = self
            .interaction_viewport_frozen_layers()
            .map(|layers| layers.iter().copied().collect());
        let annotation_scale_handle = self.displayed_annotation_scale_handle();
        let all_visible = self.annotation_all_visible();

        let visible_selection: Vec<Handle> = self
            .selected_handles_in_order()
            .into_iter()
            .filter(|handle| {
                self.session.document.get_entity(*handle).is_some_and(|entity| {
                    self.resident_entity_visible(
                        entity,
                        block,
                        frozen.as_ref(),
                        annotation_scale_handle,
                        all_visible,
                    ) && !self.on_layer_turned_off(entity)
                })
            })
            .collect();
        self.replace_selection_exact(&visible_selection);

        let targets = self.dependency_targets(DependencyKind::Layer, names);
        if !targets.has_renders() {
            return;
        }
        let previous_block = self.epochs.block_epoch;
        self.mark_layer_block_dependencies_dirty(&targets);
        // The visibility baked into wires changed, but which definitions
        // contain annotative objects and which reference them did not.
        let block_epoch = self.epochs.block_epoch;
        for (epoch, _) in self
            .memos
            .blocks_hold_annotative
            .get_mut()
            .iter_mut()
            .chain(self.memos.scale_reaching_blocks.get_mut().iter_mut())
        {
            if *epoch == previous_block {
                *epoch = block_epoch;
            }
        }
        if let Some((epoch, _)) = self.memos.solids_follow_scale.get_mut() {
            if *epoch == previous_block {
                *epoch = block_epoch;
            }
        }
        // A visibility edit has no changed geometry, object dependencies or
        // raster settings. Keep direct runs for a later LAYON and invalidate
        // only the runs that baked the changed layer into a block placement.
        {
            let mut culled = self.tessellation.tess_memo.borrow_mut();
            let mut resident = self.tessellation.resident_tess_memo.borrow_mut();
            for handle in &targets.block_users {
                culled.remove(handle);
                resident.remove(handle);
            }
            drop(resident);
            self.forget_parked_memo_runs(&targets.block_users);
        }
        let previous = self.epochs.geometry_epoch;
        let wires_only = self.layer_changes_only_wires(&targets);
        let hide_pick_replacements = names.iter().all(|name| {
            self.session.document.layers.get(name)
                .is_some_and(|layer| layer.flags.off || layer.flags.frozen)
        }).then(|| targets.block_users.iter().copied().collect());
        let changes = targets
            .renders()
            .map(|handle| (handle, ChangeKind::Modified))
            .collect();
        self.publish_visibility_delta(changes, hide_pick_replacements);
        if wires_only {
            self.keep_unchanged_placements(previous);
        }
    }

    /// A point in a dimension picture can share its drawing root with thousands
    /// of unrelated fills. Check the changed members and the pictures they can
    /// place, including currently hidden members that could reappear on LAYON.
    fn layer_changes_only_wires(&self, targets: &DependencyTargets) -> bool {
        if targets.block_users.is_empty()
            || (targets.own.is_empty() && targets.source_only.is_empty())
            || self.caches.dependency_index_cache.borrow().is_none()
            || self.block_edit.block_edit_block.is_some()
            // A mask a plugin shows with a line goes with the line's layer.
            || self.session.visibility.attached_graphics.masked().next().is_some()
        {
            return false;
        }
        let doc = &self.session.document;
        let mut visited = HashSet::default();
        let mut pending = Vec::new();
        // Bound the extra work for a layer holding an entire external drawing.
        let mut remaining = 32_768usize;
        let mut sources = targets.sources();
        loop {
            let nested = !pending.is_empty();
            let Some(handle) = pending.pop().or_else(|| sources.next()) else {
                return true;
            };
            let name = match doc.get_entity(handle) {
                Some(EntityType::Insert(insert)) => insert.block_name.as_str(),
                Some(EntityType::Dimension(dim)) => dim.base().block_name.trim(),
                Some(
                    EntityType::Point(_)
                    | EntityType::Line(_)
                    | EntityType::Arc(_)
                    | EntityType::Circle(_)
                    | EntityType::Ellipse(_)
                    | EntityType::LwPolyline(_)
                    | EntityType::Text(_)
                    | EntityType::MText(_)
                    | EntityType::AttributeDefinition(_)
                    | EntityType::AttributeEntity(_),
                ) => continue,
                // A dimension's 2D SOLID arrowhead is expanded as block wires.
                // Direct SOLIDs have a separate fill model.
                Some(EntityType::Solid(_)) if nested => continue,
                _ => return false,
            };
            let Some(record) = render_graph::block_record_by_name(doc, name) else {
                continue;
            };
            if visited.insert(record.name.as_str()) {
                let Some(left) = remaining.checked_sub(record.entity_handles.len()) else {
                    return false;
                };
                remaining = left;
                pending.extend(record.entity_handles.iter().copied());
            }
        }
    }

    fn keep_unchanged_placements(&mut self, previous: u64) {
        self.keep_unchanged_2d_placements(previous);
        let caches = &mut self.caches;
        for (epoch, _) in caches
            .mesh_cache
            .get_mut()
            .values_mut()
            .chain(caches.frozen_mesh_cache.get_mut().values_mut())
        {
            if *epoch == previous {
                *epoch = self.epochs.geometry_epoch;
            }
        }
    }

    fn keep_unchanged_2d_placements(&mut self, previous: u64) {
        let caches = &mut self.caches;
        // Only advance current entries. Keep the viewport, walk, scale and
        // selection keys intact so their usual checks still apply.
        let hatches = caches
            .hatch_cache
            .get_mut()
            .values_mut()
            .chain(caches.frozen_hatch_cache.get_mut().values_mut())
            .map(|entry| &mut entry.0);
        let masks = caches
            .wipeout_cache
            .get_mut()
            .values_mut()
            .chain(caches.frozen_wipeout_cache.get_mut().values_mut())
            .map(|entry| &mut entry.0);
        // A wire or solid can share an INSERT with a raster. Keep the image
        // lists that the viewport's detail crops refer to.
        let images = caches
            .image_cache
            .get_mut()
            .values_mut()
            .chain(caches.frozen_image_cache.get_mut().values_mut())
            .map(|entry| &mut entry.0);
        for epoch in hatches.chain(masks).chain(images) {
            if *epoch == previous {
                *epoch = self.epochs.geometry_epoch;
            }
        }
    }

    /// A viewport mask gets its own render/pick key. Advance visibility caches
    /// while leaving other keys' geometry, dependencies and wire sets intact.
    pub fn invalidate_view_visibility(&mut self) {
        self.bump_constraints_epoch();
        self.publish_visibility_delta(Vec::new(), None);
    }

    pub fn set_active_layer_walk(&mut self, visible: Option<HashSet<Handle>>) {
        let space = self.interaction_space_base_key();
        let walks = &self.session.visibility.layer_walk.visible;
        if walks.get(&space) == visible.as_ref() && walks.len() == usize::from(visible.is_some()) {
            return;
        }
        self.session.clear_other_space_layer_walks(space);
        self.session.set_space_layer_walk(space, visible);
        self.invalidate_view_visibility();
    }

    pub fn clear_layer_walk(&mut self) {
        if self.session.layer_walk_active() {
            self.session.clear_all_layer_walks();
            self.invalidate_view_visibility();
        }
    }

    fn publish_visibility_delta(
        &mut self,
        changes: Vec<(Handle, ChangeKind)>,
        hide_pick_replacements: Option<Vec<Handle>>,
    ) {
        let previous = self.epochs.geometry_epoch;
        let epoch = GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
        // These indexes describe ownership and order, which do not change with
        // visibility. Restamp only a cache that was current before this edit.
        for cached_epoch in [
            self.caches.sort_cache.get_mut().as_mut().map(|entry| &mut entry.0),
            self.caches.block_members_cache.get_mut().as_mut().map(|entry| &mut entry.0),
            self.caches.entity_block_map_cache.get_mut().as_mut().map(|entry| &mut entry.0),
            self.caches.unindexable_cache.get_mut().as_mut().map(|entry| &mut entry.0),
        ].into_iter().flatten() {
            if *cached_epoch == previous {
                *cached_epoch = epoch;
            }
        }
        for cache in self.caches.paper_viewport_cache.get_mut().values_mut() {
            if cache.epoch == previous {
                cache.epoch = epoch;
            }
        }
        self.epochs.geometry_epoch = epoch;
        self.invalidate_projection_bounds();
        self.push_geometry_delta(epoch, changes, false);
        if let Some(delta) = self.tessellation.geometry_deltas.get_mut().back_mut() {
            delta.visibility_only = true;
            delta.hide_pick_replacements = hide_pick_replacements;
        }
    }

    fn mark_layer_block_dependencies_dirty(&mut self, targets: &DependencyTargets) {
        if targets.touches_block_definition {
            let layout_blocks: HashSet<Handle> = self.session.document.objects.values()
                .filter_map(|object| match object {
                    ObjectType::Layout(layout) => Some(layout.block_record),
                    _ => None,
                })
                .collect();
            let records: HashMap<Handle, &document::tables::BlockRecord> = self.session
                .document
                .block_records
                .iter()
                .filter(|record| {
                    !layout_blocks.contains(&record.handle)
                        && !block_service::is_layout_record(&self.session.document, record)
                })
                .map(|record| (record.handle, record))
                .collect();
            let mut touched = HashSet::default();
            let mut ownerless = HashSet::default();
            for handle in targets.sources() {
                let Some(entity) = self.session.document.get_entity(handle) else {
                    continue;
                };
                let owner = entity.common().owner_handle;
                if let Some(record) = records.get(&owner) {
                    touched.insert(record.name.clone());
                } else if owner.is_null() && !targets.renders_contain(&handle) {
                    ownerless.insert(handle);
                }
            }
            if !ownerless.is_empty() {
                // Imported entities may be listed by a definition even when
                // their owner handle is absent, as in the dependency index.
                for record in records.values() {
                    if record.entity_handles.iter().any(|handle| ownerless.contains(handle)) {
                        touched.insert(record.name.clone());
                    }
                }
            }
            self.mark_block_definitions_dirty(touched);
        }
    }

    /// Lock and Fade changes appearance and editability. Rebuild just the
    /// definitions that contain a changed layer and restyle their references.
    pub fn invalidate_layer_locking(&mut self, names: &[String]) {
        let targets = self.dependency_targets(DependencyKind::Layer, names);
        if !targets.has_renders() {
            return;
        }
        self.mark_layer_block_dependencies_dirty(&targets);
        let sources: Vec<_> = targets.sources().collect();
        self.recolor_meshes_for_handles(&sources);
        let changes: Vec<_> = targets.renders()
            .map(|handle| (handle, ChangeKind::Modified))
            .collect();
        self.bump_entities_restyled(&changes);
    }

    pub fn invalidate_layer_dependencies(&mut self, names: &[String]) {
        let targets = self.dependency_targets(DependencyKind::Layer, names);
        self.invalidate_dependency_targets(targets);
    }

    pub fn invalidate_linetype_dependencies(&mut self, names: &[String]) {
        if names.is_empty() {
            return;
        }
        let wanted: HashSet<String> = names.iter().map(|name| normalize_name(name)).collect();
        let wanted_handles: HashSet<Handle> = self
            .session.document
            .line_types
            .iter()
            .filter(|lt| wanted.contains(&normalize_name(&lt.name)))
            .map(|lt| lt.handle)
            .collect();
        let affected_layers: Vec<String> = self
            .session.document
            .layers
            .iter()
            .filter(|layer| {
                wanted.contains(&normalize_name(&layer.line_type))
                    || (!wanted_handles.is_empty()
                        && self
                            .session.document
                            .layer_viewport_overrides(
                                layer.handle,
                                document::objects::KnownXRecordKind::LayerViewportLinetypeOverride,
                            )
                            .into_iter()
                            .any(|(_, value)| {
                                value
                                    .as_handle()
                                    .is_some_and(|handle| wanted_handles.contains(&handle))
                            }))
            })
            .map(|layer| layer.name.clone())
            .collect();
        let mut targets = self.dependency_targets(DependencyKind::Linetype, names);
        if !affected_layers.is_empty() {
            let layer_targets = self.dependency_targets(DependencyKind::Layer, &affected_layers);
            targets.extend_from(&layer_targets);
        }
        if targets.is_empty() {
            return;
        }
        self.invalidate_dependency_targets(targets);
        self.invalidate_dependency_index();
    }

    pub fn invalidate_text_style_dependencies(&mut self, name: &str) {
        self.invalidate_text_style_dependencies_many(&[name.to_string()]);
    }

    pub fn invalidate_text_style_dependencies_many(&mut self, names: &[String]) {
        let targets = self.dependency_targets(DependencyKind::TextStyle, names);
        self.invalidate_dependency_targets(targets);
    }

    pub fn invalidate_dim_style_dependencies(&mut self, name: &str) {
        self.invalidate_dim_style_dependencies_many(&[name.to_string()]);
    }

    pub fn invalidate_dim_style_dependencies_many(&mut self, names: &[String]) {
        let targets = self.dependency_targets(DependencyKind::DimStyle, names);
        self.invalidate_dependency_targets(targets);
    }

    pub fn invalidate_object_style_dependencies(&mut self, handles: &[Handle]) {
        if self.caches.dependency_index_cache.borrow().is_none() {
            *self.caches.dependency_index_cache.borrow_mut() =
                Some(Arc::new(self.rebuild_dependency_index()));
        }
        let mut combined = DependencyTargets::default();
        if let Some(index) = self.caches.dependency_index_cache.borrow().as_ref() {
            for handle in handles {
                let Some(target) = index.object_styles.get(handle) else {
                    continue;
                };
                combined.extend_from(target);
            }
        }
        let combined = self.with_dirty_dependencies(combined, |_| true);
        self.invalidate_dependency_targets(combined);
    }

    fn invalidate_dependency_category(
        &mut self,
        select: impl FnOnce(&SceneDependencyIndex) -> &DependencyTargets,
    ) {
        if self.caches.dependency_index_cache.borrow().is_none() {
            *self.caches.dependency_index_cache.borrow_mut() =
                Some(Arc::new(self.rebuild_dependency_index()));
        }
        let targets = self
            .caches.dependency_index_cache
            .borrow()
            .as_deref()
            .map(select)
            .cloned()
            .unwrap_or_default();
        let targets = self.with_dirty_dependencies(targets, |_| true);
        self.invalidate_dependency_targets(targets);
    }

    pub fn invalidate_point_dependencies(&mut self) {
        self.invalidate_dependency_category(|index| &index.points);
    }

    pub fn invalidate_text_geometry_dependencies(&mut self) {
        self.invalidate_dependency_category(|index| &index.text_geometry);
    }

    pub fn invalidate_annotation_dependencies(&mut self) {
        self.invalidate_dependency_category(|index| &index.annotation_geometry);
    }

    pub fn invalidate_dependency_index(&self) {
        self.caches.dependency_index_cache.borrow_mut().take();
        self.caches.dependency_dirty.borrow_mut().clear();
        self.invalidate_association_hints();
    }

    /// What an added, erased or replaced object can change besides the
    /// dependency index: the associations known to exist.
    pub(crate) fn invalidate_association_hints(&self) {
        // Objects (and so DIMASSOC associations) may have appeared or gone;
        // the direction that matters is undo/redo and plugin edits that
        // bypass `store_dimension_association_full`.
        self.content_hints.has_dimension_associations.set(None);
        // Entity additions, erasures, in-place restores (undo/redo replays
        // entity images) and plugin edits can add, drop or re-point a centre
        // association without naming a line as modified.
        self.memos.associative_centerline_source_cache.borrow_mut().take();
        self.caches.associative_centermark_source_cache.borrow_mut().take();
    }

    /// Reuse an up-to-date index or catch it up from the journal.
    /// Callers doing a single lookup can decline a full rebuild.
    fn cached_entity_index(&self) -> Option<std::cell::Ref<'_, EntityIndex>> {
        let scale = f64::from(self.display_settings.annotation_scale);
        {
            let cache = self.caches.entity_index_cache.borrow();
            if let Some((epoch, _)) = *cache {
                if epoch == self.epochs.geometry_epoch {
                    drop(cache);
                    return Some(std::cell::Ref::map(self.caches.entity_index_cache.borrow(), |c| {
                        &c.as_ref().unwrap().1
                    }));
                }
            }
        }

        // Incremental path: if the cache is only a few edits behind, patch just
        // the changed handles into the existing quadtree (which supports
        // insert/remove/update, out-of-root items falling into overflow) instead
        // of re-walking every entity. Resolve each change against the document
        // first, then apply under one borrow.
        enum IdxOp {
            Remove(Handle),
            SetBounded(Handle, [f64; 4]),
            SetUnbounded(Handle),
        }
        let cached_epoch = self.caches.entity_index_cache.borrow().as_ref().map(|c| c.0);
        if let Some(ce) = cached_epoch {
            if let Some(deltas) = self.replay_spatial_changes_since(ce) {
                let mut extras = Vec::new();
                let mut ops: Vec<IdxOp> = Vec::with_capacity(deltas.len());
                for (h, kind) in &deltas {
                    match kind {
                        ChangeKind::Record => {}
                        ChangeKind::Removed => ops.push(IdxOp::Remove(*h)),
                        ChangeKind::Added | ChangeKind::Modified => {
                            match self.session.document.get_entity(*h) {
                                None => ops.push(IdxOp::Remove(*h)),
                                Some(e) if is_unindexable_entity(e) => ops.push(IdxOp::Remove(*h)),
                                Some(e) => match indexed_aabb(
                                    &self.session.document,
                                    &self.session.visibility.attached_graphics,
                                    scale,
                                    e,
                                ) {
                                    Some(ab) => {
                                        if dimension_assoc::source_outside_bounds(e) {
                                            extras.push(*h);
                                        }
                                        ops.push(IdxOp::SetBounded(*h, ab));
                                    }
                                    None => ops.push(IdxOp::SetUnbounded(*h)),
                                },
                            }
                        }
                    }
                }
                let mut cache = self.caches.entity_index_cache.borrow_mut();
                if let Some((epoch, idx)) = cache.as_mut() {
                    // replay_since coalesces to one entry per handle, so each
                    // touched handle appears in exactly one op: sweep the
                    // unbounded list once for the whole batch instead of one
                    // retain per op (O(ops x handles) on point-heavy drawings).
                    let mut touched: HashSet<Handle> = HashSet::default();
                    let mut unbounded_pushes: Vec<Handle> = Vec::new();
                    for op in &ops {
                        match *op {
                            IdxOp::Remove(h) => {
                                idx.tree.remove(h);
                                touched.insert(h);
                            }
                            IdxOp::SetBounded(h, ab) => {
                                idx.tree.update(h, ab);
                                touched.insert(h);
                            }
                            IdxOp::SetUnbounded(h) => {
                                idx.tree.remove(h);
                                touched.insert(h);
                                unbounded_pushes.push(h);
                            }
                        }
                    }
                    idx.unbounded_handles.retain(|x| !touched.contains(x));
                    idx.unbounded_handles.extend(unbounded_pushes);
                    idx.dimension_extras.retain(|h| !touched.contains(h));
                    idx.dimension_extras.extend(extras);
                    *epoch = self.epochs.geometry_epoch;
                    drop(cache);
                    return Some(std::cell::Ref::map(self.caches.entity_index_cache.borrow(), |c| {
                        &c.as_ref().unwrap().1
                    }));
                }
            }
        }
        None
    }

    /// Spatial index + always-emit list for top-level entities. Lazily
    /// rebuilt on `geometry_epoch` change.
    ///
    /// `tree` holds entities whose `bounding_box()` is finite and
    /// non-degenerate. `unbounded_handles` holds entities whose bbox
    /// is degenerate or non-finite — the legacy `entity_aabb` treated
    /// those as `UNBOUNDED_AABB` (never culled), so the wire path must
    /// always emit them regardless of view. Inserts/Viewports/Blocks
    /// /BlockEnds are filtered out at build time and re-added by the
    /// wire path via a separate scan (their WCS bbox depends on
    /// transforms handled elsewhere).
    pub fn entity_index(&self) -> std::cell::Ref<'_, EntityIndex> {
        if let Some(index) = self.cached_entity_index() {
            return index;
        }
        let scale = f64::from(self.display_settings.annotation_scale);
        let perf = crate::perf::enabled();
        let t_aabbs_start = perf.then(iced::time::Instant::now);
        let mut items: Vec<(Handle, [f64; 4])> = Vec::new();
        let mut unbounded: Vec<Handle> = Vec::new();
        let mut dimension_extras = Vec::new();
        let mut union: Option<[f64; 4]> = None;
        // Measured side by side: one serial pass over half a million objects
        // was most of the index build at open.
        let measured: Vec<(Handle, Option<[f64; 4]>)> = {
            use crate::par::prelude::*;
            let entities: Vec<&EntityType> = self
                .session
                .document
                .entities()
                .filter(|e| !is_unindexable_entity(e))
                .inspect(|e| {
                    if dimension_assoc::source_outside_bounds(e) {
                        dimension_extras.push(e.common().handle);
                    }
                })
                .collect();
            let session = &self.session;
            let document = &session.document;
            let attached = &session.visibility.attached_graphics;
            entities
                .par_iter()
                .map(|e| (e.common().handle, indexed_aabb(document, attached, scale, e)))
                .collect()
        };
        for (handle, aabb) in measured {
            match aabb {
                Some(ab) => {
                    union = Some(match union {
                        None => ab,
                        Some(u) => [
                            u[0].min(ab[0]),
                            u[1].min(ab[1]),
                            u[2].max(ab[2]),
                            u[3].max(ab[3]),
                        ],
                    });
                    items.push((handle, ab));
                }
                None => unbounded.push(handle),
            }
        }
        let aabbs_ms = crate::perf::elapsed_ms(t_aabbs_start);
        let root = match union {
            Some(u) => {
                let w = (u[2] - u[0]).max(1.0);
                let h = (u[3] - u[1]).max(1.0);
                let mx = w * 0.01;
                let my = h * 0.01;
                [u[0] - mx, u[1] - my, u[2] + mx, u[3] + my]
            }
            None => [-1.0, -1.0, 1.0, 1.0],
        };
        let t_tree_start = perf.then(iced::time::Instant::now);
        let tree = pick::quadtree::QuadTree::from_items(root, items);
        let tree_ms = crate::perf::elapsed_ms(t_tree_start);

        if perf {
            crate::perf_record!(
                "[perf] entity_index-rebuild aabbs={:.1}ms tree={:.1}ms entities={} root={:?}",
                aabbs_ms,
                tree_ms,
                tree.len(),
                root,
            );
        }

        *self.caches.entity_index_cache.borrow_mut() = Some((
            self.epochs.geometry_epoch,
            EntityIndex {
                tree,
                unbounded_handles: unbounded,
                dimension_extras,
            },
        ));
        std::cell::Ref::map(self.caches.entity_index_cache.borrow(), |c| &c.as_ref().unwrap().1)
    }

    /// Resolve the active layout and annotation context for tessellation.
    ///
    /// This scans the drawing's objects for the annotation scale and for the
    /// current layout. A pass over many entities takes it one time, at its
    /// first entity, and gives it to [`Self::tessellate_one_in`].
    fn tessellation_context(&self) -> TessellationContext {
        #[cfg(any(test, feature = "test-hooks"))]
        TESSELLATION_CONTEXTS.with(|count| count.set(count.get() + 1));
        let (bg, anno, annotation_scale_handle, paper) = self.tessellation_style();
        (bg, anno, annotation_scale_handle, std::cell::OnceCell::new(), paper)
    }

    fn tessellation_style(&self) -> ([f32; 4], f32, Option<Handle>, bool) {
        let is_model = self.session.current_layout == "Model";
        let bg = if is_model {
            self.view_state.bg_color
        } else {
            self.view_state.paper_bg_color
        };
        let anno = if is_model {
            self.display_settings.annotation_scale
        } else if let Some(viewport) = self.session.active_viewport {
            self.viewport_annotation_multiplier(viewport)
        } else {
            1.0
        };
        let annotation_scale_handle = if is_model {
            crate::scene::annotative::scale_handle_by_name(
                &self.session.document,
                &self.session.document.header.current_annotation_scale,
            )
        } else if let Some(viewport) = self.session.active_viewport {
            self.viewport_scale_handle(viewport)
        } else {
            self.session.paper_annotation_scale_handle()
        };
        (bg, anno, annotation_scale_handle, !is_model)
    }

    fn tessellate_one(&self, e: &EntityType) -> Vec<WireModel> {
        self.tessellate_one_in(&std::cell::OnceCell::new(), e)
    }

    /// [`Self::tessellate_one`] for a pass over many entities: the first call
    /// resolves the context into `context` and the later calls use it. The
    /// scene cannot change during the pass, so the context stays correct. A
    /// pass that tessellates nothing resolves nothing, as before.
    fn tessellate_one_in(
        &self,
        context: &std::cell::OnceCell<TessellationContext>,
        e: &EntityType,
    ) -> Vec<WireModel> {
        let (bg, anno, annotation_scale_handle, blk_cache, paper) =
            context.get_or_init(|| self.tessellation_context());
        let (bg, anno, annotation_scale_handle, paper) =
            (*bg, *anno, *annotation_scale_handle, *paper);
        let blk_cache = self.tessellation_needs_cache(e).then(|| {
            blk_cache.get_or_init(|| {
                self.block_cache_arc_for(
                    annotation_scale_handle,
                    self.annotation_all_visible(),
                    self.session.active_viewport,
                )
            }).as_ref()
        });
        // tessellate_one is used for one-off lookups (hit test, properties).
        // Skip culling here so the caller always gets the full geometry.
        let viewport_lt = paper.then_some(1.0).map(viewport_walk::ViewportLt::plain);
        let mut wires = tessellate_entity_in(
            &self.session.document,
            &self.session.selection_set.selected,
            self.session.active_viewport,
            bg,
            anno,
            annotation_scale_handle,
            e,
            blk_cache,
            None,
            None,
            viewport_lt.as_ref(),
            self.session.visibility.marks(),
            self.display_options(),
        );
        // Same solid-corner snaps as the resident paths, so one-off consumers
        // (overlay changed-wires, edit previews) agree with hit-test/snap.
        self.attach_solid_snaps(e.common().handle, &mut wires);
        self.shade_constraint_wires(e.common().owner_handle, &mut wires);
        wires
    }

    /// The wires of many objects, in order, as [`Self::tessellate_one_in`]
    /// gives them one by one. A long list is worked out on all cores: a block
    /// holding tens of thousands of objects takes seconds on one.
    fn tessellate_all(&self, entities: &[&EntityType]) -> Vec<WireModel> {
        self.tessellate_all_with_block(entities, None)
    }

    fn tessellate_all_with_block(&self, entities: &[&EntityType], isolated: Option<&str>) -> Vec<WireModel> {
        const MIN_PARALLEL: usize = 256;
        if entities.is_empty() {
            return Vec::new();
        }
        let context = self.tessellation_context();
        let (bg, anno, annotation_scale_handle, blk_cache, paper) = &context;
        if entities.iter().any(|e| self.tessellation_needs_cache(e)) {
            let cache = if let Some(name) = isolated {
                // A thumbnail has no depth test. Its references need only
                // the definitions reachable from this block.
                Arc::new(cache::block_cache::BlockCache::build_for_block(
                    &self.session.document,
                    name,
                    1.0,
                    *annotation_scale_handle,
                    self.annotation_all_visible(),
                    *bg,
                    self.session.active_viewport,
                    &Default::default(),
                    self.display_options(),
                ))
            } else {
                self.block_cache_arc_for(
                    *annotation_scale_handle,
                    self.annotation_all_visible(),
                    self.session.active_viewport,
                )
            };
            let _ = blk_cache.set(cache);
        }
        if entities.len() < MIN_PARALLEL {
            let context = std::cell::OnceCell::from(context);
            return entities.iter().flat_map(|e| self.tessellate_one_in(&context, e)).collect();
        }
        use crate::par::prelude::*;
        let (bg, anno, annotation_scale_handle, paper) = (*bg, *anno, *annotation_scale_handle, *paper);
        let blk_cache = blk_cache.get().map(Arc::as_ref);
        let document = &self.session.document;
        let selected = &self.session.selection_set.selected;
        let active_viewport = self.session.active_viewport;
        let marks = self.session.visibility.marks();
        let viewport_lt = paper.then_some(1.0).map(viewport_walk::ViewportLt::plain);
        let display_options = self.display_options();
        let mut tessellated: Vec<Vec<WireModel>> = entities
            .par_iter()
            .map(|e| {
                tessellate_entity_in(
                    document,
                    selected,
                    active_viewport,
                    bg,
                    anno,
                    annotation_scale_handle,
                    e,
                    blk_cache.filter(|cache| {
                        entity_uses_block_cache(e) || cache.refedit_placements.is_some()
                    }),
                    None,
                    None,
                    viewport_lt.as_ref(),
                    marks,
                    display_options,
                )
            })
            .collect();
        for (e, wires) in entities.iter().zip(&mut tessellated) {
            self.attach_solid_snaps(e.common().handle, wires);
            self.shade_constraint_wires(e.common().owner_handle, wires);
        }
        tessellated.into_iter().flatten().collect()
    }

    /// `doc(hidden)` public only so `benches/model_space_handle_lookup.rs`
    /// can time the real production lookup.
    #[doc(hidden)]
    pub fn model_space_block_handle(&self) -> Handle {
        let key = (
            self.epochs.geometry_epoch,
            self.epochs.layout_epoch,
            self.session.document.objects.len(),
        );
        if let Some((geometry, layout, objects, handle)) = self.caches.model_space_block_cache.get() {
            if (geometry, layout, objects) == key {
                return handle;
            }
        }
        let handle = self.resolve_model_space_block_handle();
        self.caches.model_space_block_cache
            .set(Some((key.0, key.1, key.2, handle)));
        handle
    }

    fn resolve_model_space_block_handle(&self) -> Handle {
        // Primary: Layout object's block_record (DWG reader sets this).
        if let Some(h) = self.session.document.objects.values().find_map(|obj| {
            if let ObjectType::Layout(l) = obj {
                if l.name == "Model" && !l.block_record.is_null() {
                    Some(l.block_record)
                } else {
                    None
                }
            } else {
                None
            }
        }) {
            return h;
        }
        // Fallback for DXF files: conventional block-record name.
        self.session.document
            .block_records
            .get("*Model_Space")
            .map(|br| br.handle)
            .unwrap_or(Handle::NULL)
    }

    /// Compute the axis-aligned bounding box of all model-space entities.
    /// Result is epoch-cached so repeated ZOOM E / auto-fit calls are O(1).
    pub fn model_space_extents(&self) -> Option<(glam::DVec3, glam::DVec3)> {
        {
            let cached = *self.caches.model_extents_cache.borrow();
            if let Some((epoch, ext)) = cached {
                if epoch == self.epochs.geometry_epoch || self.model_space_unchanged_since(epoch) {
                    self.caches.model_extents_cache.borrow_mut().as_mut().map(|(e, _)| *e = self.epochs.geometry_epoch);
                    return ext;
                }
            }
        }
        // Measured from a resident set that is already up to date, patched per
        // edited entity: this runs from view() and every viewport camera, and
        // used to tessellate the whole model (or refold every wire) on the UI
        // thread after each edit. Until a set has caught up (the frame that
        // patches it comes after view()), the previous extents serve; they
        // only frame depth and grids.
        let result = match self.compute_model_space_extents(false) {
            Some(result) => result,
            None => {
                if let Some((_, previous)) = *self.caches.model_extents_cache.borrow() {
                    return previous;
                }
                self.compute_model_space_extents(true).flatten()
            }
        };
        *self.caches.model_extents_cache.borrow_mut() = Some((self.epochs.geometry_epoch, result));
        result
    }

    /// The AABB centre of the current selection, in absolute world coordinates
    /// (same space as `Camera::target`) — the point the 3D view orbits around
    /// when something is selected. `None` keeps the current camera target as
    /// the orbit centre. (#229)
    pub fn orbit_pivot(&self) -> Option<glam::DVec3> {
        self.navigation_selection_bounds()
            .map(|(min, max)| (min + max) * 0.5)
    }

    pub fn navigation_selection_bounds(&self) -> Option<(glam::DVec3, glam::DVec3)> {
        if self.session.selection_set.selected.is_empty() {
            return None;
        }
        let model_view = self.session.current_layout == "Model" || self.session.active_viewport.is_some();
        let block = if self.session.active_viewport.is_some() {
            self.model_space_block_handle()
        } else {
            self.current_layout_block_handle()
        };
        let scale = if model_view {
            crate::scene::annotative::scale_handle_by_name(
                &self.session.document,
                &self.session.document.header.current_annotation_scale,
            )
        } else {
            self.session.paper_annotation_scale_handle()
        };
        let wires = self.wires_for_block_culled(
            block,
            None,
            None,
            None,
            None,
            scale,
            self.annotation_all_visible(),
            None,
            Some(&self.session.selection_set.selected),
        );
        let mut min = glam::DVec3::splat(f64::INFINITY);
        let mut max = glam::DVec3::splat(f64::NEG_INFINITY);
        let mut any = false;
        let mut include = |point: glam::DVec3| {
            if point.is_finite() {
                min = min.min(point);
                max = max.max(point);
                any = true;
            }
        };
        for wire in &wires {
            let Some(h) = Self::handle_from_wire_name(&wire.name) else {
                continue;
            };
            if !self.session.selection_set.selected.contains(&h) {
                continue;
            }
            for (index, &[x, y, z]) in wire.points.iter().enumerate() {
                let [lx, ly, lz] = wire.points_low.get(index).unwrap_or([0.0; 3]);
                include(glam::DVec3::new(
                    x as f64 + lx as f64,
                    y as f64 + ly as f64,
                    z as f64 + lz as f64,
                ));
            }
        }
        for set in self.interaction_meshes_arc().iter() {
            let Some(handle) = set.entity_handle() else {
                continue;
            };
            if !self.session.selection_set.selected.contains(&handle) {
                continue;
            }
            if let Some(aabb) = mesh_interaction_aabb(set) {
                include(glam::DVec3::new(aabb[0], aabb[1], aabb[2]));
                include(glam::DVec3::new(aabb[3], aabb[4], aabb[5]));
            }
        }
        if any {
            Some((min, max))
        } else {
            None
        }
    }

    /// [`Scene::model_space_extents`] as of this very epoch, tessellating
    /// what has not been yet: for framing (ZOOM EXTENTS, fitting a viewport)
    /// right after an edit, before the frame that catches the sets up.
    pub fn model_space_extents_exact(&self) -> Option<(glam::DVec3, glam::DVec3)> {
        let cached = *self.caches.model_extents_cache.borrow();
        if let Some((epoch, extents)) = cached {
            if epoch == self.epochs.geometry_epoch || self.model_space_unchanged_since(epoch) {
                self.caches.model_extents_cache.borrow_mut().as_mut().map(|(e, _)| *e = self.epochs.geometry_epoch);
                return extents;
            }
        }
        let result = self.compute_model_space_extents(true).flatten();
        *self.caches.model_extents_cache.borrow_mut() = Some((self.epochs.geometry_epoch, result));
        result
    }

    /// Whether every edit since `epoch` touched only objects outside model
    /// space (a viewport added to a sheet, paper annotation): the model's
    /// extents then stand. A new viewport fits itself to the model, and
    /// measuring it again tessellated a model set of its own (450 ms).
    fn model_space_unchanged_since(&self, epoch: u64) -> bool {
        let model = self.model_space_block_handle();
        let document = &self.session.document;
        let Some(changes) = self.replay_since(epoch) else {
            return false;
        };
        // On a sheet: a block member is no such object, its references draw
        // it in model space.
        let sheets = self.session.layout_block_handles();
        changes.iter().all(|(handle, kind)| {
            !matches!(kind, ChangeKind::Removed)
                && document.get_entity(*handle).is_some_and(|entity| {
                    let owner = entity.common().owner_handle;
                    owner != model && sheets.contains(&owner)
                })
        })
    }

    /// `None` when `allow_build` is false and no up-to-date resident set of
    /// model space exists to measure.
    fn compute_model_space_extents(
        &self,
        allow_build: bool,
    ) -> Option<Option<(glam::DVec3, glam::DVec3)>> {
        let model_block = self.model_space_block_handle();
        // Shared with ZOOM EXTENTS so the two never disagree about what the
        // drawing covers. The previous walk here read only `key_vertices`,
        // which is empty for every tessellated curve (see `WireModel`) — so
        // circles, arcs, ellipses and splines contributed nothing, and
        // neither did hatches or images. Everything that reads drawing
        // extents (plot Extents, sheet-set framing, viewport auto-fit,
        // SpaceMouse model bounds) inherited that blind spot.
        if let Some((min, max)) = self.visible_block_bounds_with(model_block, allow_build)? {
            return Some(Some((min, max)));
        }
        // Last resort: saved EXTMIN/EXTMAX before the wire cache is built.
        const SANE_EXTENT: f64 = 1.0e16;
        let h = &self.session.document.header;
        let hmin = h.model_space_extents_min;
        let hmax = h.model_space_extents_max;
        if hmin.x < hmax.x
            && hmin.y < hmax.y
            && hmin.x.abs() < SANE_EXTENT
            && hmax.x.abs() < SANE_EXTENT
            && hmin.y.abs() < SANE_EXTENT
            && hmax.y.abs() < SANE_EXTENT
        {
            return Some(Some((
                glam::DVec3::new(hmin.x, hmin.y, hmin.z),
                glam::DVec3::new(hmax.x, hmax.y, hmax.z),
            )));
        }
        Some(None)
    }

    /// Set a newly created viewport's `view_target` and `view_height` so that
    /// all model-space content is visible at a reasonable scale.
    pub fn auto_fit_viewport(&mut self, vp_handle: Handle) {
        self.fit_viewport_to_model(vp_handle, 1.1);
    }

    /// Fit a viewport's view to the model-space content, with `margin` (1 is
    /// tight) around it.
    pub fn fit_viewport_to_model(&mut self, vp_handle: Handle, margin: f64) {
        let extents = self.model_space_extents_exact();
        let (min, max) = match extents {
            Some(e) => e,
            None => return,
        };
        let center = (min + max) * 0.5;

        let vp = match self.session.document.get_entity_mut(vp_handle) {
            Some(document::EntityType::Viewport(vp)) => vp,
            _ => return,
        };
        let direction = glam::DVec3::new(
            vp.view_direction.x,
            vp.view_direction.y,
            vp.view_direction.z,
        )
        .normalize_or(glam::DVec3::Z);
        // The extents box as seen along the view direction: its span across
        // the view's right and up axes. Looking down Z that is its X/Y size.
        let right = glam::DVec3::Z.cross(direction).normalize_or(glam::DVec3::X);
        let up = direction.cross(right);
        let (mut span_right, mut span_up) = ((f64::MAX, f64::MIN), (f64::MAX, f64::MIN));
        for corner in 0..8 {
            let point = glam::DVec3::new(
                if corner & 1 == 0 { min.x } else { max.x },
                if corner & 2 == 0 { min.y } else { max.y },
                if corner & 4 == 0 { min.z } else { max.z },
            );
            let (along_right, along_up) = (point.dot(right), point.dot(up));
            span_right = (span_right.0.min(along_right), span_right.1.max(along_right));
            span_up = (span_up.0.min(along_up), span_up.1.max(along_up));
        }
        let content_w = (span_right.1 - span_right.0).max(1e-3);
        let content_h = (span_up.1 - span_up.0).max(1e-3);

        // Aim at the model's centre; a plan view keeps it on the XY plane.
        vp.view_target.x = center.x;
        vp.view_target.y = center.y;
        vp.view_target.z = if direction == glam::DVec3::Z {
            0.0
        } else {
            center.z
        };

        // Choose the scale that fits both dimensions with the margin.
        let scale_w = vp.width / (content_w * margin);
        let scale_h = vp.height / (content_h * margin);
        let fit_scale = scale_w.min(scale_h).min(1000.0).max(1e-6);

        vp.custom_scale = fit_scale;
        vp.view_height = vp.height / fit_scale;
    }
}

/// A page setup never initialized: no paper size and no media name (the
/// reference writes a layout so until it is first opened).
pub fn page_setup_uninitialized(layout: &document::objects::Layout) -> bool {
    layout.paper_size.trim().is_empty() && layout.paper_width <= 0.0 && layout.paper_height <= 0.0
}

/// A layout written as never opened: the page setup fields back to the
/// uninitialized state and no viewports, as the reference stores a layout
/// it has not opened yet. A layout already holding a viewport onto the model
/// (one added by automation) is plainly set up and is written as it is.
pub fn write_layout_unopened(document: &mut document::Document, layout_name: &str) {
    let block = document.objects.values().find_map(|object| match object {
        ObjectType::Layout(layout) if layout.name == layout_name => Some(layout.block_record),
        _ => None,
    });
    let has_model_view = document.entities().any(|entity| {
        matches!(entity, EntityType::Viewport(viewport)
            if Some(viewport.common.owner_handle) == block
                && !Scene::is_sheet_viewport(document, viewport))
    });
    if has_model_view {
        return;
    }
    let fresh = document::objects::Layout::new(layout_name);
    let mut block = Handle::NULL;
    for object in document.objects.values_mut() {
        if let ObjectType::Layout(layout) = object {
            if layout.name == layout_name {
                block = layout.block_record;
                layout.paper_size = fresh.paper_size.clone();
                layout.paper_width = fresh.paper_width;
                layout.paper_height = fresh.paper_height;
                layout.plot_rotation = fresh.plot_rotation;
                layout.plot_paper_units = fresh.plot_paper_units;
                layout.min_limits = fresh.min_limits;
                layout.max_limits = fresh.max_limits;
                layout.min_extents = fresh.min_extents;
                layout.max_extents = fresh.max_extents;
            }
        }
    }
    drop_layout_viewports(document, block);
}

/// Takes a layout's sheet (overall paper) viewport out of its block (entity
/// and membership). Viewports onto the model are the user's drawing and stay:
/// a file may carry them on a layout whose page setup was never filled in.
pub fn drop_layout_viewports(document: &mut document::Document, block: Handle) {
    if block.is_null() {
        return;
    }
    let viewports: Vec<Handle> = document
        .entities()
        .filter_map(|entity| match entity {
            EntityType::Viewport(viewport)
                if viewport.common.owner_handle == block
                    && Scene::is_sheet_viewport(document, viewport) =>
            {
                Some(viewport.common.handle)
            }
            _ => None,
        })
        .collect();
    for handle in &viewports {
        document.remove_entity(*handle);
    }
    if let Some(record) = document
        .block_records
        .iter_mut()
        .find(|record| record.handle == block)
    {
        record
            .entity_handles
            .retain(|handle| !viewports.contains(handle));
    }
    for object in document.objects.values_mut() {
        if let ObjectType::Layout(layout) = object {
            if layout.block_record == block {
                layout
                    .viewports
                    .retain(|handle| !viewports.contains(handle));
                if viewports.contains(&layout.viewport) {
                    layout.viewport = Handle::NULL;
                }
            }
        }
    }
}

/// A selection box drawn right to left on the screen is a crossing, left to
/// right a window — for a dragged box and for two typed corners alike. A box
/// with no width on the screen (its corners within half a pixel across) is a
/// crossing too, as in the reference.
pub fn selection_box_crossing(anchor: iced::Point, current: iced::Point) -> bool {
    current.x < anchor.x + 0.5
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod section_tests;

#[cfg(test)]
mod journal_tests;

/// The associative families append their re-solved handles to a
/// `bump_entities` change list through one shared membership structure: each
/// handle is appended once, in family order, and a handle the edit already
/// named — or an earlier family appended — is never appended again.
#[cfg(test)]
mod associative_refresh_dedup_tests;

#[cfg(test)]
mod viewport_hidden_handles_tests;

/// Delta-undo round-trips: a recorded entity-only edit must be exactly
/// invertible (undo restores the pre-edit images) and re-appliable (redo
/// restores the post-edit images), including handle preservation and no
/// duplication of a re-inserted handle in its owning block record.
#[cfg(test)]
mod delta_undo_tests;

#[cfg(test)]
mod redraw_tests;

#[cfg(test)]
mod material_opacity_tests;

#[cfg(test)]
mod layout_cache_tests;

#[cfg(test)]
mod update_entities_batch_tests;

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

#[cfg(test)]
mod text_halo_tests;
#[cfg(test)]
mod viewport_edge_text_tests;

#[cfg(test)]
mod world_box_handle_tests;

/// The per-viewport wipeout cache must outlive an edit that cannot have moved
/// a mask, and must not outlive one that can.
#[cfg(test)]
mod wipeout_viewport_cache_tests;

#[cfg(test)]
mod block_incremental_invalidation;

// A test sets this to make the next `add_entity` panic when the entity is
// in the document and has no undo record and no display model yet: a stop
// in the middle of a change.
#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    pub static TEST_PANIC_AFTER_DOCUMENT_ADD: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// A double-single coordinate (`hi` + `lo`) as one f64 point.
fn split_sum(hi: [f32; 3], lo: [f32; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| hi[i] as f64 + lo[i] as f64)
}

/// An f64 point as a double-single coordinate (`hi`, `lo`).
fn split_f64(point: [f64; 3]) -> ([f32; 3], [f32; 3]) {
    let hi = point.map(|v| v as f32);
    let lo = [0, 1, 2].map(|i| (point[i] - hi[i] as f64) as f32);
    (hi, lo)
}

/// The placement that takes `base`'s image plane onto `clone`'s, read from
/// three of their corners: the affine map the gather applied to an image
/// inside a block reference. `None` for a degenerate quad.
fn image_clone_placement(
    base: &ImageModel,
    clone: &ImageModel,
) -> Option<impl Fn([f64; 3]) -> [f64; 3]> {
    let corner = |m: &ImageModel, i: usize| split_sum(m.corners[i], m.corners_low[i]);
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (b0, k0) = (corner(base, 0), corner(clone, 0));
    let (e1, e2) = (sub(corner(base, 1), b0), sub(corner(base, 2), b0));
    let (f1, f2) = (sub(corner(clone, 1), k0), sub(corner(clone, 2), k0));
    let (a, b, c) = (dot(e1, e1), dot(e1, e2), dot(e2, e2));
    let det = a * c - b * b;
    if !(det > 1.0e-12 * a * c) {
        return None;
    }
    Some(move |p: [f64; 3]| {
        let d = sub(p, b0);
        let (r1, r2) = (dot(d, e1), dot(d, e2));
        let (u, v) = ((c * r1 - b * r2) / det, (a * r2 - b * r1) / det);
        [0, 1, 2].map(|i| k0[i] + u * f1[i] + v * f2[i])
    })
}

/// Whether two fill sets draw the same fills: the same models in the same
/// order, over the same shared boundaries, with the same pattern, colour,
/// scale and placement. Shared data is compared by pointer first and by
/// value otherwise, since each build makes its own boundaries; floats are
/// compared exactly, so two sets are merged only when nothing they draw can
/// differ.
fn same_fills(a: &[HatchModel], b: &[HatchModel]) -> bool {
    fn same_arc<T: ?Sized + PartialEq>(x: &Option<Arc<T>>, y: &Option<Arc<T>>) -> bool {
        match (x, y) {
            (Some(x), Some(y)) => Arc::ptr_eq(x, y) || x == y,
            (None, None) => true,
            _ => false,
        }
    }
    // Boundaries separate their rings with NaN, which no `==` matches:
    // points are compared bit for bit.
    fn same_points<const N: usize, F: Copy + Into<f64>>(x: &[[F; N]], y: &[[F; N]]) -> bool {
        x.len() == y.len()
            && x.iter().zip(y).all(|(x, y)| {
                x.iter().zip(y).all(|(&a, &b)| {
                    let (a, b): (f64, f64) = (a.into(), b.into());
                    a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
                })
            })
    }
    fn same_boundary<F: Copy + Into<f64>>(x: &Option<Arc<Vec<[F; 2]>>>, y: &Option<Arc<Vec<[F; 2]>>>) -> bool {
        match (x, y) {
            (Some(x), Some(y)) => Arc::ptr_eq(x, y) || same_points(x, y),
            (None, None) => true,
            _ => false,
        }
    }
    use model::hatch_model::{FillPlane, GradientArea, HatchPattern};
    fn same_area(x: &Option<GradientArea>, y: &Option<GradientArea>) -> bool {
        match (x, y) {
            (Some(GradientArea::Frame(x)), Some(GradientArea::Frame(y))) => x == y,
            (Some(GradientArea::Outline(x)), Some(GradientArea::Outline(y))) => {
                Arc::ptr_eq(x, y) || same_points(x, y)
            }
            (None, None) => true,
            _ => false,
        }
    }
    fn same_plane(x: &Option<FillPlane>, y: &Option<FillPlane>) -> bool {
        match (x, y) {
            (Some(x), Some(y)) => x.origin == y.origin && x.x_axis == y.x_axis && x.y_axis == y.y_axis,
            (None, None) => true,
            _ => false,
        }
    }
    fn same_pattern(x: &HatchPattern, y: &HatchPattern) -> bool {
        match (x, y) {
            (HatchPattern::Solid, HatchPattern::Solid) => true,
            (HatchPattern::Pattern(x), HatchPattern::Pattern(y)) => {
                x.len() == y.len()
                    && x.iter().zip(y).all(|(x, y)| {
                        x.angle_deg == y.angle_deg
                            && x.x0 == y.x0
                            && x.y0 == y.y0
                            && x.dx == y.dx
                            && x.dy == y.dy
                            && x.dashes == y.dashes
                    })
            }
            (
                HatchPattern::Gradient { angle_deg, color2, kind, invert, shift, frame },
                HatchPattern::Gradient {
                    angle_deg: other_angle,
                    color2: other_color2,
                    kind: other_kind,
                    invert: other_invert,
                    shift: other_shift,
                    frame: other_frame,
                },
            ) => {
                angle_deg == other_angle
                    && color2 == other_color2
                    && kind == other_kind
                    && invert == other_invert
                    && shift == other_shift
                    && same_area(frame, other_frame)
            }
            _ => false,
        }
    }
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.entity == y.entity
                && (Arc::ptr_eq(&x.boundary, &y.boundary) || same_points(&x.boundary, &y.boundary))
                && same_boundary(&x.boundary_wcs, &y.boundary_wcs)
                && same_boundary(&x.fill_plane_boundary, &y.fill_plane_boundary)
                && same_arc(&x.boundary_exterior, &y.boundary_exterior)
                && same_arc(&x.boundary_sources, &y.boundary_sources)
                && same_arc(&x.boundary_paths, &y.boundary_paths)
                && same_arc(&x.effective_layer, &y.effective_layer)
                && same_plane(&x.fill_plane, &y.fill_plane)
                && same_pattern(&x.pattern, &y.pattern)
                && x.name == y.name
                && x.color == y.color
                && x.aci == y.aci
                && x.scale == y.scale
                && x.angle_offset == y.angle_offset
                && x.line_weight_px == y.line_weight_px
                && x.draw_depth == y.draw_depth
                && x.style == y.style
                && x.world_origin == y.world_origin
                && x.pattern_origin == y.pattern_origin
                && x.render_instance == y.render_instance
        })
}
