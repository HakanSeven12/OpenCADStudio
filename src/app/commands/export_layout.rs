//! `EXPORTLAYOUT`: a sheet as it looks, written to the model space of a new
//! drawing (#6449). The paper space objects are taken as they are. What a
//! viewport shows is copied to the sheet at the viewport's scale, with the
//! viewport's layer settings, and trimmed at its border: lines, arcs,
//! polylines and meshes are cut, any other object that crosses it is clipped
//! as a block (XCLIP). Solids become the lines seen of them.
//!
//! All of it happens in a copy; the open drawing is not touched.

use super::*;
use crate::command::EntityTransform;
use crate::entities::dim_override;
use crate::scene::clip_boundary::{clip_entity, ClipBoundary, ClipKeep, ClipOutcome};
use crate::scene::viewport_ref::ViewportFrame;
use document::objects::{KnownXRecordKind, ObjectType};
use document::types::{Color, LineWeight, Transform, Transparency, Vector2};
use document::{Document, EntityType, Handle};
use glam::{DMat3, DMat4, DVec2, DVec3};
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;

/// What a viewport shows a layer with instead of the layer's own settings.
#[derive(Clone, Default)]
struct Shown {
    color: Option<Color>,
    linetype: Option<String>,
    weight: Option<LineWeight>,
    transparency: Option<Transparency>,
}

impl Shown {
    fn applies(&self, common: &document::entities::EntityCommon) -> bool {
        self.color.is_some() && common.color == Color::ByLayer
            || self.linetype.is_some() && by_layer(&common.linetype)
            || self.weight.is_some() && common.line_weight == LineWeight::ByLayer
            || self.transparency.is_some() && common.transparency == Transparency::ByLayer
    }

    fn apply(&self, common: &mut document::entities::EntityCommon) {
        if let Some(color) = self.color.filter(|_| common.color == Color::ByLayer) {
            common.color = color;
        }
        if let Some(linetype) = self.linetype.clone().filter(|_| by_layer(&common.linetype)) {
            common.linetype = linetype;
            common.linetype_handle = None;
        }
        if let Some(weight) = self.weight.filter(|_| common.line_weight == LineWeight::ByLayer) {
            common.line_weight = weight;
        }
        if let Some(value) = self.transparency.filter(|_| common.transparency == Transparency::ByLayer) {
            common.transparency = value;
        }
    }
}

fn by_layer(linetype: &str) -> bool {
    linetype.is_empty() || linetype.eq_ignore_ascii_case("ByLayer")
}

/// The layers as one viewport shows them.
struct ViewLayers {
    shown: FxHashMap<String, Shown>,
    /// Frozen in the viewport.
    frozen: FxHashSet<String>,
    /// The definitions copied for this viewport, by the name and the layer
    /// their layer 0 stands for.
    blocks: FxHashMap<(String, String), String>,
    /// The length of a dash on the sheet for one in the model: the scale of
    /// the viewport when the drawing measures dashes in the model
    /// (PSLTSCALE 0), else 1. The scale of a block does not change its dashes.
    dashes: f64,
}

impl ViewLayers {
    fn of(document: &Document, viewport: Handle, hidden: &std::collections::HashSet<Handle, impl std::hash::BuildHasher>, scale: f64) -> Self {
        let mut shown = FxHashMap::default();
        let mut frozen = FxHashSet::default();
        for layer in document.layers.iter() {
            let key = layer.name.to_uppercase();
            if hidden.contains(&layer.handle) {
                frozen.insert(key.clone());
            }
            let value = |kind| {
                let all = document.layer_viewport_overrides(layer.handle, kind);
                all.into_iter().find(|(of, _)| *of == viewport).map(|(_, value)| value)
            };
            let settings = Shown {
                color: value(KnownXRecordKind::LayerViewportColorOverride)
                    .and_then(|value| value.as_i32())
                    .map(crate::scene::view::render::layer_override_color),
                linetype: value(KnownXRecordKind::LayerViewportLinetypeOverride)
                    .and_then(|value| value.as_handle())
                    .and_then(|handle| document.line_types.iter().find(|line| line.handle == handle))
                    .map(|line| line.name.clone()),
                weight: value(KnownXRecordKind::LayerViewportLineweightOverride)
                    .and_then(|value| value.as_i32())
                    .map(|value| LineWeight::from_value(value as i16)),
                transparency: value(KnownXRecordKind::LayerViewportAlphaOverride)
                    .and_then(|value| value.as_i32())
                    .map(|value| Transparency::from_alpha_value(value as u32)),
            };
            if settings.color.is_some()
                || settings.linetype.is_some()
                || settings.weight.is_some()
                || settings.transparency.is_some()
            {
                shown.insert(key, settings);
            }
        }
        let dashes = if document.header.paper_space_linetype_scaling { 1.0 } else { scale };
        Self { shown, frozen, blocks: FxHashMap::default(), dashes }
    }

    /// Whether an object on `layer` is drawn with dashes.
    fn dashed(&self, document: &Document, common: &document::entities::EntityCommon, layer: &str) -> bool {
        let of_layer = || {
            let shown = self.settings(layer).and_then(|settings| settings.linetype.as_deref());
            shown.or_else(|| Some(document.layers.get(layer)?.line_type.as_str())).unwrap_or("Continuous")
        };
        let linetype = if by_layer(&common.linetype) { of_layer() } else { &common.linetype };
        !linetype.is_empty() && !linetype.eq_ignore_ascii_case("Continuous")
    }

    fn settings(&self, layer: &str) -> Option<&Shown> {
        self.shown.get(&layer.to_uppercase())
    }

    /// The object with the viewport's settings. A block whose contents look
    /// different in the viewport gets a definition of its own.
    fn dress(&mut self, scene: &mut crate::scene::Scene, entity: &mut EntityType) {
        if let Some(settings) = self.settings(&entity.common().layer) {
            settings.apply(entity.common_mut());
        }
        // A pattern measured in the model goes on being that long.
        entity.common_mut().linetype_scale *= self.dashes;
        if let EntityType::Insert(insert) = entity {
            for attribute in &mut insert.attributes {
                if let Some(settings) = self.settings(&attribute.common.layer) {
                    settings.apply(&mut attribute.common);
                }
            }
            let layer = insert.common.layer.clone();
            insert.block_name = self.block(scene, &insert.block_name.clone(), &layer);
        }
    }

    fn block(&mut self, scene: &mut crate::scene::Scene, name: &str, layer: &str) -> String {
        if self.shown.is_empty() && self.frozen.is_empty() && self.dashes == 1.0 {
            return name.to_string();
        }
        let key = (name.to_uppercase(), layer.to_uppercase());
        if let Some(known) = self.blocks.get(&key) {
            return known.clone();
        }
        // A definition that holds itself is left as it is.
        self.blocks.insert(key.clone(), name.to_string());
        let document = &scene.session.document;
        let Some(record) = document.block_records.get(name) else {
            return name.to_string();
        };
        let base = match document.get_entity(record.block_entity_handle) {
            Some(EntityType::Block(block)) => block.base_point,
            _ => Default::default(),
        };
        let (units, members) = (record.units, record.entity_handles.clone());
        let mut changed = false;
        let mut contents = Vec::with_capacity(members.len());
        for member in members {
            let Some(entity) = scene.session.document.get_entity(member) else { continue };
            if matches!(entity, EntityType::Block(_) | EntityType::BlockEnd(_)) {
                continue;
            }
            let mut entity = entity.clone();
            // Layer 0 in a block stands for the layer of the reference.
            let own = if entity.common().layer == "0" { layer.to_string() } else { entity.common().layer.clone() };
            if self.frozen.contains(&own.to_uppercase()) {
                changed = true;
                continue;
            }
            if let Some(settings) = self.settings(&own).filter(|settings| settings.applies(entity.common())) {
                settings.apply(entity.common_mut());
                changed = true;
            }
            if self.dashes != 1.0 && self.dashed(&scene.session.document, entity.common(), &own) {
                entity.common_mut().linetype_scale *= self.dashes;
                changed = true;
            }
            if let EntityType::Insert(insert) = &mut entity {
                let nested = self.block(scene, &insert.block_name.clone(), &own);
                changed |= !nested.eq_ignore_ascii_case(&insert.block_name);
                insert.block_name = nested;
            }
            contents.push(entity);
        }
        if !changed {
            return name.to_string();
        }
        let copy = crate::scene::assoc_array::next_anonymous_name(&scene.session.document);
        let Ok(record) = scene.session.add_block_record(&copy, base) else {
            return name.to_string();
        };
        for entity in contents {
            let _ = scene.session.add_block_member(record, entity);
        }
        let _ = scene.session.close_block_definition(record, &copy);
        if let Some(record) = scene.session.document.block_records.get_mut(&copy) {
            record.units = units;
        }
        self.blocks.insert(key, copy.clone());
        copy
    }
}

/// Model space to the sheet: the way it is turned, and the whole mapping.
fn placement(frame: &ViewportFrame) -> (DMat3, DMat4) {
    let turn = DMat3::from_rotation_z(frame.twist) * frame.plan;
    let target = DMat3::from_rotation_z(frame.twist) * frame.model_target.extend(0.0);
    let shift = frame.paper_center.extend(0.0) - target * frame.scale;
    (turn, DMat4::from_translation(shift) * DMat4::from_scale(DVec3::splat(frame.scale)) * DMat4::from_mat3(turn))
}

fn transform(matrix: DMat4) -> Transform {
    let rows = matrix.transpose().to_cols_array_2d();
    Transform { matrix: document::types::Matrix4 { m: rows } }
}

/// The object as the viewport shows it at its annotation scale, with the
/// sizes of that scale as its own.
fn at_scale(document: &Document, entity: &EntityType, scale: Option<Handle>, multiplier: f64) -> EntityType {
    use crate::scene::annotative as anno;
    let factor = f64::from(anno::effective_annotation_scale_for(document, entity, multiplier as f32, scale));
    let mut shown = anno::entity_for_annotation_context(document, entity, scale).into_owned();
    let style = |name: &str| document.dim_styles.get(name).map_or(1.0, |style| style.dimscale);
    let annotative = anno::is_annotative(document, entity) || anno::annotation_style_is_annotative(document, entity);
    let sized = |name: &str, common: &mut document::entities::EntityCommon| {
        let own = dim_override::real(&common.extended_data, 40).unwrap_or_else(|| style(name));
        // 0 follows the viewport, as an annotative object does.
        let size = if annotative {
            factor
        } else if own.abs() < 1.0e-12 {
            multiplier
        } else {
            own
        };
        dim_override::set_on_common(common, 40, Some(document::xdata::XDataValue::Real(size)));
    };
    match &mut shown {
        EntityType::Text(text) => text.height *= factor,
        EntityType::MText(text) => text.height *= factor,
        EntityType::Dimension(dimension) => {
            let name = dimension.base().style_name.clone();
            sized(&name, &mut dimension.base_mut().common);
            // Its picture shows the size of another scale.
            if annotative {
                dimension.base_mut().block_name.clear();
            }
        }
        EntityType::Leader(leader) => {
            let name = leader.dimension_style.clone();
            sized(&name, &mut leader.common);
        }
        EntityType::Tolerance(tolerance) => {
            let name = tolerance.dimension_style_name.clone();
            sized(&name, &mut tolerance.common);
        }
        _ => {}
    }
    shown
}

/// A dimension drawn at another size: the size of its text and arrows goes
/// with it, and the measured value stays the one of the model.
fn keep_measure(document: &Document, entity: &mut EntityType, scale: f64) {
    use document::xdata::XDataValue::Real;
    let resize = |common: &mut document::entities::EntityCommon| {
        if let Some(size) = dim_override::real(&common.extended_data, 40) {
            dim_override::set_on_common(common, 40, Some(Real(size * scale)));
        }
    };
    match entity {
        EntityType::Dimension(dimension) => {
            let style = document.dim_styles.get(&dimension.base().style_name).map_or(1.0, |style| style.dimlfac);
            let common = &mut dimension.base_mut().common;
            let factor = dim_override::real(&common.extended_data, 144).unwrap_or(style);
            // Below zero it counts on a sheet only, and this was in the model.
            let factor = if factor <= 0.0 { 1.0 } else { factor };
            dim_override::set_on_common(common, 144, Some(Real(factor / scale)));
            resize(common);
        }
        EntityType::Leader(leader) => resize(&mut leader.common),
        EntityType::Tolerance(tolerance) => resize(&mut tolerance.common),
        _ => {}
    }
}

fn is_body(entity: &EntityType) -> bool {
    matches!(entity, EntityType::Solid3D(_) | EntityType::Surface(_) | EntityType::Region(_) | EntityType::Body(_))
}

fn polyline(points: &[[f64; 2]], closed: bool) -> EntityType {
    let mut line = document::entities::LwPolyline::new();
    line.vertices = points.iter().map(|p| document::entities::LwVertex::new(Vector2::new(p[0], p[1]))).collect();
    line.is_closed = closed;
    EntityType::LwPolyline(line)
}

struct Sheet {
    scene: crate::scene::Scene,
    layout: String,
    notes: Vec<String>,
}

impl Sheet {
    /// The border of a viewport on the sheet.
    fn border(&self, viewport: &document::entities::Viewport) -> Vec<[f64; 2]> {
        if crate::entities::viewport::is_clipped(viewport) {
            let outline = self.scene.clip_boundary_polygon(viewport.clip_boundary_handle, 0.0);
            if outline.len() > 2 {
                return outline.iter().map(|p| [f64::from(p[0]), f64::from(p[1])]).collect();
            }
        }
        let (x, y) = (viewport.center.x, viewport.center.y);
        let (w, h) = (viewport.width * 0.5, viewport.height * 0.5);
        vec![[x - w, y - h], [x + w, y - h], [x + w, y + h], [x - w, y + h]]
    }

    fn layer_visible(&self, layer: &str) -> bool {
        self.scene.session.document.layers.get(layer).is_none_or(|layer| !layer.flags.off && !layer.flags.frozen)
    }

    /// Copies onto the sheet, in the order given.
    fn place(&mut self, entities: &[EntityType], by: Option<&EntityTransform>) -> Vec<Handle> {
        use crate::scene::clipboard::{kernel, ClipboardDeps};
        let document = &mut self.scene.session.document;
        let deps = ClipboardDeps::capture(document, entities);
        kernel::paste_entities_kernel(document, entities, &deps, by, kernel::PasteSpace::Layout(&self.layout)).0
    }

    /// What `viewport` shows, on the sheet; the handles in drawing order.
    fn viewport(&mut self, handle: Handle) -> Vec<Handle> {
        let Some(EntityType::Viewport(viewport)) = self.scene.session.document.get_entity(handle).cloned() else {
            return Vec::new();
        };
        let border = self.border(&viewport);
        let mut placed = Vec::new();
        if viewport.status.is_on {
            match (self.scene.viewport_frame(handle), ClipBoundary::new(border.clone())) {
                (Some(frame), Some(boundary)) => placed = self.contents(handle, &frame, &boundary, &border),
                _ => self
                    .notes
                    .push(crate::t!("a viewport with a perspective view was left empty").into_owned()),
            }
        }
        // The border itself, where it is drawn.
        if self.layer_visible(&viewport.common.layer) && !viewport.common.invisible {
            let mut line = polyline(&border, true);
            let from = &viewport.common;
            let common = line.common_mut();
            (common.layer, common.color) = (from.layer.clone(), from.color);
            (common.linetype, common.line_weight) = (from.linetype.clone(), from.line_weight);
            placed.extend(self.place(&[line], None));
        }
        placed
    }

    fn contents(
        &mut self,
        viewport: Handle,
        frame: &ViewportFrame,
        boundary: &ClipBoundary,
        border: &[[f64; 2]],
    ) -> Vec<Handle> {
        let (turn, matrix) = placement(frame);
        let hidden = self.scene.viewport_hidden_handles(viewport);
        let mut layers = ViewLayers::of(&self.scene.session.document, viewport, &hidden, frame.scale);
        let scale = self.scene.viewport_scale_handle(viewport);
        let multiplier = match scale.and_then(|scale| self.scene.session.document.objects.get(&scale)) {
            Some(ObjectType::Scale(scale)) => scale.inverse_factor(),
            _ => 1.0 / frame.scale,
        };
        let show_all = self.scene.annotation_all_visible();
        let (lo, hi) = border.iter().fold((DVec2::MAX, DVec2::MIN), |(lo, hi), p| {
            (lo.min(DVec2::from_array(*p)), hi.max(DVec2::from_array(*p)))
        });
        let model = self.scene.model_space_block_handle();
        let mut order: Vec<Handle> = Vec::new();
        for entity in self.scene.session.document.entities() {
            let common = entity.common();
            if common.owner_handle != model
                || common.invisible
                || hidden.contains(&common.handle)
                || layers.frozen.contains(&common.layer.to_uppercase())
                || !self.layer_visible(&common.layer)
                || matches!(entity, EntityType::Viewport(_) | EntityType::Block(_) | EntityType::BlockEnd(_))
                || crate::scene::annotative::annotative_offscale_for(
                    &self.scene.session.document,
                    common,
                    scale,
                    show_all,
                )
            {
                continue;
            }
            // Out of the view by its box: not worth a copy.
            let bounds = crate::scene::bounds::entities_bounds(&self.scene.session.document, &[common.handle]);
            if let Some(b) = bounds.filter(|_| !crate::scene::annotative::is_annotative(&self.scene.session.document, entity)) {
                let (mut low, mut high) = (DVec2::MAX, DVec2::MIN);
                for corner in 0..8 {
                    let pick = |bit: usize, a: f64, b: f64| if corner & bit == 0 { a } else { b };
                    let at = matrix.transform_point3(DVec3::new(
                        pick(1, b.min.x, b.max.x),
                        pick(2, b.min.y, b.max.y),
                        pick(4, b.min.z, b.max.z),
                    ));
                    (low, high) = (low.min(at.truncate()), high.max(at.truncate()));
                }
                // Half its size again: text and wide lines reach out of it.
                let room = (high - low) * 0.5 + DVec2::splat(1.0e-9);
                if low.is_finite() && high.is_finite() && ((high + room).cmplt(lo).any() || (low - room).cmpgt(hi).any()) {
                    continue;
                }
            }
            order.push(common.handle);
        }
        let order = ocs_session::copy_entities::in_drawing_order(&self.scene.session.document, &order);
        let mut bodies = Vec::new();
        let mut entities = Vec::new();
        for handle in order {
            let Some(entity) = self.scene.session.document.get_entity(handle).cloned() else { continue };
            if is_body(&entity) {
                bodies.push(handle);
                continue;
            }
            let mut shown = at_scale(&self.scene.session.document, &entity, scale, multiplier);
            keep_measure(&self.scene.session.document, &mut shown, frame.scale);
            layers.dress(&mut self.scene, &mut shown);
            entities.push(shown);
        }
        let by = EntityTransform::Affine(transform(matrix));
        let copies = self.place(&entities, Some(&by));
        for &copy in &copies {
            crate::scene::annotative::set_entity_annotative(&mut self.scene.session.document, copy, false);
        }
        let mut placed = self.trim(&copies, boundary, border);
        placed.extend(self.bodies(&bodies, turn, matrix, &mut layers, boundary));
        placed
    }

    /// Cut the copies at the border; what cannot be cut is clipped as a block.
    fn trim(&mut self, copies: &[Handle], boundary: &ClipBoundary, border: &[[f64; 2]]) -> Vec<Handle> {
        self.scene.bump_geometry();
        let drawn = self.scene.drawn_points(self.scene.current_layout_block_handle());
        let mut kept = Vec::new();
        for &handle in copies {
            let Some(entity) = self.scene.session.document.get_entity(handle).cloned() else { continue };
            // These go by their insertion point there, which is not enough here.
            let cut = match &entity {
                EntityType::Insert(_) | EntityType::Text(_) | EntityType::MText(_) => None,
                _ => clip_entity(boundary, ClipKeep::Inside, true, &entity),
            };
            match cut {
                Some(ClipOutcome::Unchanged) => kept.push(handle),
                Some(ClipOutcome::Erase) => {
                    self.scene.session.document.remove_entity(handle);
                }
                Some(ClipOutcome::Cut(pieces)) => {
                    self.scene.session.document.remove_entity(handle);
                    kept.extend(self.place(&pieces, None));
                }
                _ => {
                    let points: Vec<[f64; 2]> = match drawn.get(&handle) {
                        Some(points) if !points.is_empty() => points.iter().map(|p| [p[0], p[1]]).collect(),
                        _ => {
                            let b = entity.as_entity().bounding_box();
                            vec![[b.min.x, b.min.y], [b.max.x, b.min.y], [b.max.x, b.max.y], [b.min.x, b.max.y]]
                        }
                    };
                    let (lo, hi) = extents(&points);
                    if points.iter().all(|p| boundary.contains(*p)) {
                        kept.push(handle);
                    } else if apart((lo, hi), extents(border)) {
                        self.scene.session.document.remove_entity(handle);
                    } else {
                        kept.extend(self.clip_as_block(handle, border, (lo, hi)));
                    }
                }
            }
        }
        kept
    }

    /// One object in a block of its own that shows only the inside of the
    /// border. A block without a clip of its own takes it directly.
    fn clip_as_block(&mut self, handle: Handle, border: &[[f64; 2]], extents: ([f64; 2], [f64; 2])) -> Option<Handle> {
        use crate::scene::pick::xclip;
        let entity = self.scene.session.document.get_entity(handle)?.clone();
        let direct = matches!(&entity, EntityType::Insert(insert)
            if insert.attributes.is_empty()
                && insert.column_count <= 1
                && insert.row_count <= 1
                && xclip::filter_handle(&self.scene.session.document, handle).is_none());
        let insert = if direct {
            handle
        } else {
            let name = crate::scene::assoc_array::next_anonymous_name(&self.scene.session.document);
            let record = self.scene.session.add_block_record(&name, Default::default()).ok()?;
            let common = entity.common().clone();
            // The object itself moves in, with what hangs on it.
            self.scene.session.document.remove_entity(handle);
            self.scene.session.add_block_member_as(record, entity, handle).ok()?;
            self.scene.session.close_block_definition(record, &name).ok()?;
            let mut insert = document::entities::Insert::new(name, Default::default());
            insert.common.layer = common.layer;
            self.place(&[EntityType::Insert(Box::new(insert))], None).pop()?
        };
        xclip::set_insert_clip(&mut self.scene.session.document, insert, border, false, extents);
        Some(insert)
    }

    /// The lines seen of the solids, on the layer of the solid they belong to.
    fn bodies(
        &mut self,
        handles: &[Handle],
        turn: DMat3,
        matrix: DMat4,
        layers: &mut ViewLayers,
        boundary: &ClipBoundary,
    ) -> Vec<Handle> {
        if handles.is_empty() {
            return Vec::new();
        }
        self.scene.restore_solid_models(handles);
        let mut looks: Vec<(document::entities::EntityCommon, Vec<_>)> = Vec::new();
        let mut missing = 0;
        for handle in handles {
            let (Some(entity), Some(body)) =
                (self.scene.session.document.get_entity(*handle), self.scene.models.solid_models.get(handle))
            else {
                missing += 1;
                continue;
            };
            let from = entity.common();
            let mut look = document::entities::EntityCommon::default();
            (look.layer, look.color) = (from.layer.clone(), from.color);
            (look.linetype, look.line_weight) = (from.linetype.clone(), from.line_weight);
            look.transparency = from.transparency;
            if let Some(settings) = layers.settings(&look.layer) {
                settings.apply(&mut look);
            }
            let same = |known: &document::entities::EntityCommon| {
                known.layer == look.layer
                    && known.color == look.color
                    && known.linetype == look.linetype
                    && known.line_weight == look.line_weight
            };
            match looks.iter_mut().find(|(known, _)| same(known)) {
                Some((_, bodies)) => bodies.push(body.clone()),
                None => looks.push((look, vec![body.clone()])),
            }
        }
        if missing > 0 {
            self.notes.push(crate::tf!("{missing} solid(s) could not be read and were left out").into_owned());
        }
        let (x, y, sight) = (turn.row(0).to_array(), turn.row(1).to_array(), (-turn.row(2)).to_array());
        let all: Vec<_> = looks.iter().flat_map(|(_, bodies)| bodies.iter().cloned()).collect();
        if all.is_empty() {
            return Vec::new();
        }
        let lines = |bodies: &[_]| -> Result<Vec<EntityType>, String> {
            let curves = ocs_solid::model::flat_view(bodies, x, y, sight)?;
            let (runs, others) = crate::app::model_ops::flatshot_chains(curves);
            let mut found: Vec<EntityType> = runs
                .iter()
                .map(|run| {
                    let closed = run.len() > 3 && run.first() == run.last();
                    polyline(if closed { &run[..run.len() - 1] } else { run }, closed)
                })
                .collect();
            found.extend(
                others
                    .iter()
                    .filter_map(|(curve, span)| crate::app::solid_edit_ops::curve_entity(curve, *span, DVec3::ZERO)),
            );
            Ok(found)
        };
        // The whole view decides what is hidden; which solid a line belongs to
        // is read off the view of each look alone.
        let mut seen = match lines(&all) {
            Ok(seen) => seen,
            Err(error) => {
                self.notes.push(crate::tf!("the solids of a viewport were left out: {error}").into_owned());
                return Vec::new();
            }
        };
        let alone: Vec<Vec<[DVec2; 2]>> = match looks.len() {
            1 => Vec::new(),
            _ => looks.iter().map(|(_, bodies)| lines(bodies).map(|all| all.iter().flat_map(chords).collect()).unwrap_or_default()).collect(),
        };
        for line in &mut seen {
            let owner = middle(line).and_then(|at| {
                let distance = |chords: &Vec<[DVec2; 2]>| chords.iter().map(|chord| off(at, chord)).fold(f64::MAX, f64::min);
                (0..alone.len()).min_by(|a, b| distance(&alone[*a]).total_cmp(&distance(&alone[*b])))
            });
            let look = &looks[owner.unwrap_or(0)].0;
            let common = line.common_mut();
            (common.layer, common.color) = (look.layer.clone(), look.color);
            (common.linetype, common.line_weight) = (look.linetype.clone(), look.line_weight);
            common.transparency = look.transparency;
        }
        // The view is turned already: only its scale and place are left.
        let flat = DMat4::from_translation(matrix.w_axis.truncate())
            * DMat4::from_scale(DVec3::splat(matrix.transform_vector3(turn.transpose() * DVec3::X).length()));
        let copies = self.place(&seen, Some(&EntityTransform::Affine(transform(flat))));
        let border = boundary.corners().to_vec();
        self.trim(&copies, boundary, &border)
    }
}

fn extents(points: &[[f64; 2]]) -> ([f64; 2], [f64; 2]) {
    points.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| {
        ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])])
    })
}

fn apart(a: ([f64; 2], [f64; 2]), b: ([f64; 2], [f64; 2])) -> bool {
    (0..2).any(|axis| a.1[axis] < b.0[axis] || b.1[axis] < a.0[axis])
}

fn chords(entity: &EntityType) -> Vec<[DVec2; 2]> {
    let points = crate::entities::curve::entity_curve(entity).map(|curve| curve.tessellate(16.0)).unwrap_or_default();
    points.windows(2).map(|pair| [DVec2::new(pair[0][0], pair[0][1]), DVec2::new(pair[1][0], pair[1][1])]).collect()
}

fn middle(entity: &EntityType) -> Option<DVec2> {
    let chords = chords(entity);
    chords.get(chords.len() / 2).map(|[a, b]| (*a + *b) * 0.5)
}

fn off(at: DVec2, [a, b]: &[DVec2; 2]) -> f64 {
    let along = *b - *a;
    let t = if along.length_squared() > 0.0 { ((at - *a).dot(along) / along.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    at.distance(*a + along * t)
}

/// `document` with a model view of all its objects. The view of a new drawing
/// looks at the origin, past the sheet.
fn showing_all(document: Document) -> Document {
    let mut scene = crate::scene::Scene::new();
    scene.session.document = document;
    scene.restore_saved_camera();
    scene.fit_all();
    scene.sync_camera_to_document();
    scene.session.document
}

/// The sheet `layout` of `source` as a drawing of its own, and what of it
/// could not be taken over.
pub(in crate::app) fn export_layout(source: &Document, layout: &str) -> Result<(Document, Vec<String>), String> {
    let mut scene = crate::scene::Scene::new();
    scene.session.document = source.clone();
    scene.sync_annotation_scale_from_header();
    scene.set_current_layout(layout.to_string());
    let locked: Vec<String> =
        scene.session.document.layers.iter().filter(|layer| layer.is_locked()).map(|layer| layer.name.clone()).collect();
    for name in &locked {
        if let Some(layer) = scene.session.document.layers.get_mut(name) {
            layer.unlock();
        }
    }
    let block = scene.current_layout_block_handle();
    let (_, sheet_view, viewports) = scene.paper_viewport_handles();
    let sheet_frozen = scene.viewport_hidden_handles(sheet_view);
    let sheet: Vec<Handle> = scene
        .session
        .document
        .entities()
        .filter(|entity| {
            let common = entity.common();
            let frozen = scene.session.document.layers.get(&common.layer).is_some_and(|layer| sheet_frozen.contains(&layer.handle));
            common.owner_handle == block
                && !frozen
                && !common.invisible
                && !matches!(entity, EntityType::Viewport(_) | EntityType::Block(_) | EntityType::BlockEnd(_))
        })
        .map(|entity| entity.common().handle)
        .collect();
    let sheet = ocs_session::copy_entities::in_drawing_order(&scene.session.document, &sheet);
    // The outline of a clipped viewport is drawn as the viewport's border.
    let outlines: FxHashSet<Handle> = viewports
        .iter()
        .filter_map(|viewport| match scene.session.document.get_entity(*viewport) {
            Some(EntityType::Viewport(v)) if crate::entities::viewport::is_clipped(v) => Some(v.clip_boundary_handle),
            _ => None,
        })
        .collect();
    let units = scene.session.document.objects.values().find_map(|object| match object {
        ObjectType::Layout(found) if found.name.eq_ignore_ascii_case(layout) => Some(found.plot_paper_units),
        _ => None,
    });
    let mut work = Sheet { scene, layout: layout.to_string(), notes: Vec::new() };
    let mut all: Vec<Handle> = Vec::new();
    for viewport in Arc::unwrap_or_clone(viewports) {
        all.extend(work.viewport(viewport));
    }
    all.extend(sheet.into_iter().filter(|handle| !outlines.contains(handle)));
    let Sheet { mut scene, notes, .. } = work;
    // The new drawing takes the objects in the order of the block.
    let document = &mut scene.session.document;
    document
        .objects
        .retain(|_, object| !matches!(object, ObjectType::SortEntitiesTable(table) if table.block_owner_handle == block));
    if let Some(record) = document.block_records.iter_mut().find(|record| record.handle == block) {
        let listed: FxHashSet<Handle> = all.iter().copied().collect();
        let rest: Vec<Handle> = record.entity_handles.iter().copied().filter(|handle| !listed.contains(handle)).collect();
        record.entity_handles = all.iter().copied().chain(rest).collect();
    }
    let mut out = crate::modules::insert::wblock::extract_entities_to_doc(document, &all)?;
    for name in &locked {
        if let Some(layer) = out.layers.get_mut(name) {
            layer.lock();
        }
    }
    let (from, to) = (&source.header, &mut out.header);
    // The sheet is measured in what it is printed in.
    to.insertion_units = match units {
        Some(0) => 1,
        Some(1) => 4,
        _ => from.insertion_units,
    };
    to.linetype_scale = from.linetype_scale;
    to.point_display_mode = from.point_display_mode;
    to.point_display_size = from.point_display_size;
    to.fill_mode = from.fill_mode;
    to.lineweight_display = from.lineweight_display;
    out.version = source.version;
    Ok((showing_all(out), notes))
}

/// Write an exported sheet. On the web it is a download.
pub(super) fn write_drawing(document: Document, path: &std::path::Path) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    crate::io::save_wblock_snapshot(document, path, None)?;
    #[cfg(target_arch = "wasm32")]
    {
        let ext = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let bytes = crate::io::save_to_bytes(&document, &ext, document.version)?;
        crate::sys::download_bytes(
            &path.file_name().unwrap_or_default().to_string_lossy(),
            &bytes,
        );
    }
    Ok(())
}

pub(super) fn is_open_drawing(app: &OpenCADStudio, path: &std::path::Path) -> bool {
    app.tabs
        .iter()
        .any(|tab| tab.current_path.as_deref() == Some(path))
}

fn start_export_layout(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let file = command_text.split_once(' ').map_or("", |(_, rest)| rest).trim().trim_matches('"').to_string();
    let layout = app.tabs[i].scene.session.current_layout.clone();
    if layout == "Model" {
        app.command_line
            .push_error(crate::t!("EXPORTLAYOUT: switch to the layout to export first.").as_ref());
        return Some(app.finish_dispatch(command_text));
    }
    if file.is_empty() {
        let drawing = app.tabs[i].current_path.as_ref().and_then(|path| path.file_stem()).map(|name| name.to_string_lossy().into_owned());
        let name = format!("{}_{layout}.dwg", drawing.unwrap_or_else(|| "Drawing".into()));
        #[cfg(not(target_arch = "wasm32"))]
        if !app.lifecycle.headless && !app.file_prompts_on_command_line() {
            let folder = app.tabs[i].current_path.as_ref().and_then(|path| path.parent()).map(std::path::Path::to_path_buf);
            return Some(Task::perform(
                async move {
                    let mut dialog = crate::sys::file_dialog()
                        .add_filter("DWG", &["dwg"])
                        .add_filter("DXF", &["dxf"])
                        .set_file_name(name);
                    if let Some(folder) = folder {
                        dialog = dialog.set_directory(folder);
                    }
                    dialog.save_file().await.map(|picked| crate::sys::handle_path(&picked))
                },
                |picked| match picked {
                    Some(path) => Message::Command(format!("EXPORTLAYOUT \"{}\"", path.display())),
                    None => Message::Noop,
                },
            ));
        }
        let command = crate::command::FreeTextValuePromptCommand::new("EXPORTLAYOUT", "EXPORTLAYOUT  Enter name of output file:");
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
        return Some(app.finish_dispatch(command_text));
    }
    if app.lifecycle.read_only {
        app.command_line
            .push_error(crate::t!("Read-only session (--read-only): saving is disabled.").as_ref());
        return Some(app.finish_dispatch(command_text));
    }
    let mut path = std::path::PathBuf::from(&file);
    if path.extension().is_none() {
        path.set_extension("dwg");
    }
    if is_open_drawing(app, &path) {
        app.command_line
            .push_error(crate::t!("EXPORTLAYOUT: that drawing is open. Choose another name.").as_ref());
        return Some(app.finish_dispatch(command_text));
    }
    app.finish_all_pending_history();
    let made = export_layout(&app.tabs[i].scene.session.document, &layout);
    let written = made.and_then(|(document, notes)| write_drawing(document, &path).map(|()| notes));
    let name = path.display();
    match written {
        Ok(notes) => {
            for note in notes {
                app.command_line.push_warning(&format!("EXPORTLAYOUT: {note}"));
            }
            app.command_line.push_output(crate::tf!("EXPORTLAYOUT: layout {layout} written to {name}").as_ref());
        }
        Err(error) => app.command_line.push_error(crate::tf!("EXPORTLAYOUT: {name} was not written: {error}").as_ref()),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["EXPORTLAYOUT"], start_export_layout));
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: "EXPORTLAYOUT ", start: start_export_layout });

#[cfg(test)]
mod tests {
    use super::*;
    use document::types::Vector3;

    /// A 1:10 viewport of 100 x 100 on the sheet: a line that leaves it is cut
    /// at the border, a layer frozen in it is left out, a dimension keeps its
    /// value, and a block across the border is clipped there.
    #[test]
    fn a_sheet_becomes_a_drawing() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        for line in [
            "CIRCLE 0,0 50",
            "LINE -200,0 2000,0 ",
            "LINE 5000,0 6000,0 ",
            "DIMLINEAR 0,0 300,0 150,100",
            "CIRCLE 5000,5000 100",
            "-BLOCK WHEEL 5000,5000 L ",
            "-INSERT WHEEL 500,0 1 1 0",
        ] {
            let _ = app.run_command_line(line);
        }
        let document = &mut app.tabs[i].scene.session.document;
        let mut layer = document::tables::Layer::new("Hidden");
        layer.handle = document.allocate_handle();
        document.layers.add_or_replace(layer);
        let circle = document.entities().find(|e| matches!(e, EntityType::Circle(_))).unwrap().common().handle;
        document.get_entity_mut(circle).unwrap().common_mut().layer = "Hidden".into();
        let _ = app.run_command_line("LAYOUT S Layout1");
        let scene = &mut app.tabs[i].scene;
        let block = scene.current_layout_block_handle();
        let old: Vec<Handle> = scene.viewport_list().into_iter().map(|viewport| viewport.handle).collect();
        scene.erase_entities(&old);
        let mut viewport = document::entities::Viewport::new();
        viewport.id = 2;
        viewport.center = Vector3::new(150.0, 100.0, 0.0);
        (viewport.width, viewport.height) = (100.0, 100.0);
        viewport.view_height = 1000.0;
        viewport.view_center = Vector3::new(0.0, 0.0, 0.0);
        viewport.status.is_on = true;
        viewport.common.owner_handle = block;
        viewport.frozen_layers = vec![scene.session.document.layers.get("Hidden").unwrap().handle];
        scene.add_entity(EntityType::Viewport(Box::new(viewport)));
        let mut note = document::entities::Text::with_value("Sheet note", Vector3::new(20.0, 20.0, 0.0));
        note.height = 5.0;
        scene.add_entity(EntityType::Text(Box::new(note)));
        let (out, notes) = export_layout(&scene.session.document, "Layout1").expect("the sheet");
        assert!(notes.is_empty(), "{notes:?}");
        let model = out.header.model_space_block_handle;
        let all: Vec<&EntityType> = out.entities().filter(|entity| entity.common().owner_handle == model).collect();
        let kinds: Vec<&str> = all.iter().map(|entity| crate::entities::names::dxf_name(entity)).collect();
        let lines: Vec<[f64; 4]> = all
            .iter()
            .filter_map(|entity| match entity {
                EntityType::Line(line) => Some([line.start.x, line.start.y, line.end.x, line.end.y].map(|v| (v * 1000.0).round() / 1000.0)),
                _ => None,
            })
            .collect();
        assert_eq!(lines, [[130.0, 100.0, 200.0, 100.0]], "{kinds:?}");
        assert!(!all.iter().any(|entity| matches!(entity, EntityType::Circle(_) | EntityType::Viewport(_))), "{kinds:?}");
        assert!(all.iter().any(|entity| matches!(entity, EntityType::Text(text) if text.value == "Sheet note")));
        let border = all.iter().find_map(|entity| match entity {
            EntityType::LwPolyline(line) => Some(line),
            _ => None,
        });
        assert_eq!(border.map(|line| line.vertices.len()), Some(4), "{kinds:?}");
        let (dimension, common) = all
            .iter()
            .find_map(|entity| match entity {
                EntityType::Dimension(dimension) => Some((dimension.measurement(), entity.common())),
                _ => None,
            })
            .expect("the dimension");
        let factor = dim_override::real(&common.extended_data, 144).expect("DIMLFAC");
        assert!((dimension * factor - 300.0).abs() < 1.0e-6, "{dimension} x {factor}");
        let insert = all.iter().find(|entity| matches!(entity, EntityType::Insert(_))).expect("the block").common().handle;
        assert!(crate::scene::pick::xclip::filter_handle(&out, insert).is_some());
        // The drawing itself is as it was.
        assert_eq!(app.tabs[i].scene.session.document.entities().filter(|e| matches!(e, EntityType::Circle(_))).count(), 2);
    }
}
