//! Where a leader and the block at its end meet, and where the block is drawn.
//!
//! A line runs along the landing through the middle of the block or, when the
//! block is attached by it, through its insertion point. The landing ends where
//! that line first meets the block, and at the middle or the insertion point
//! itself when it meets nothing. All that draws a line counts, whatever its
//! layer, and a text as the box around it; hatches and points do not, nor the
//! attributes that take a value. A leader without a drawn landing runs on to the
//! insertion point of a block attached by it (measured).
//!
//! The format draws the block where it is stored. Older versions of this program
//! drew it by its landing whatever they stored, and [`keeps_its_place`] tells the
//! places they left behind: those blocks still go by their landing.

use document::entities::{
    AttributeEntity, BlockContentConnectionType, LeaderContentType, MultiLeader,
};
use document::objects::{ObjectContextKind, ObjectType};
use document::types::Vector3;
use document::{Document, EntityType, Handle};
use glam::{DMat2, DVec2, DVec3};
use ocs_geom::geom2d::{intersect, Curve, Line, Polyline, PolylineVertex, Tolerance, Transform};

use crate::entities::annotative::{annotation_scales_dict, as_dict};
use crate::entities::block_ref::{block_base_point, insert_matrix, insert_transform};
use crate::entities::bounds::{block_definition_bounds, entity_bounds_in};
use crate::entities::curve::entity_curve_xy;
use crate::entities::multileader::{
    block_content_insert, drawn_block_scale, landing_end, stored_block, toward_the_text,
};
use crate::entities::multileader_plane::{coordinates_of, dvec, vector};
use crate::entities::solid::wcs_corners;

/// The lines of a block, seen from its insertion point.
#[derive(Clone, Debug)]
pub struct BlockOutline {
    /// Its lines and curves, polylines taken apart.
    curves: Vec<Curve>,
    /// The lowest and the highest corner of the box around all it draws.
    corners: [DVec3; 2],
}

impl BlockOutline {
    pub fn of(document: &Document, name: &str) -> Self {
        let base = block_base_point(document, name);
        let from_the_base = Transform::translation([-base.x, -base.y]);
        let curves = lines_of(document, name, &mut Vec::new())
            .iter()
            .filter_map(|curve| curve.transformed(&from_the_base))
            .collect();
        let drawn = block_definition_bounds(document, name);
        let drawn = drawn.map(|around| [around.min, around.max].map(dvec));
        let constant = members(document, name)
            .filter_map(constant_text)
            .map(|text| {
                let (low, high) = entity_bounds_in(document, &text);
                [low, high].map(|at| DVec3::from(at) - dvec(base))
            });
        let around = |a: [DVec3; 2], b: [DVec3; 2]| [a[0].min(b[0]), a[1].max(b[1])];
        let corners = drawn.into_iter().chain(constant).reduce(around);
        Self {
            curves,
            corners: corners.unwrap_or_default(),
        }
    }

    /// The outline of the block a multileader holds.
    fn held_by(ml: &MultiLeader, document: &Document) -> Option<Self> {
        let block = ml.block_content_handle?;
        if ml.content_type != LeaderContentType::Block {
            return None;
        }
        let mut records = document.block_records.iter();
        let record = records.find(|record| record.handle == block)?;
        Some(Self::of(document, &record.name))
    }

    /// The step from the insertion point of the block, as `ml` draws it, to where
    /// the landing of its first leader ends.
    fn to_the_landing(&self, ml: &MultiLeader) -> Vector3 {
        self.to_a_landing(ml, way_of_the_landing(ml))
    }

    /// The same for a landing that runs along `toward`.
    fn to_a_landing(&self, ml: &MultiLeader, toward: Vector3) -> Vector3 {
        let by_its_insertion = ml.block_connection_type == BlockContentConnectionType::BasePoint;
        if by_its_insertion && !ml.enable_dogleg {
            return Vector3::ZERO;
        }
        let plane = coordinates_of(ml);
        let toward = plane.vector_to_local(dvec(toward));
        let scale = drawn_block_scale(ml);
        let drawn = DMat2::from_angle(ml.context.block_rotation)
            * DMat2::from_diagonal(DVec2::new(scale.x, scale.y));
        let middle = (self.corners[0] + self.corners[1]) * 0.5;
        let through = if by_its_insertion {
            DVec2::ZERO
        } else {
            middle.truncate()
        };
        let met = self.first_met(through, drawn.inverse() * toward.truncate());
        // It ends as high as the middle of the block, whose lines lie in one plane.
        let height = match met {
            None if by_its_insertion => 0.0,
            _ => middle.z * scale.z,
        };
        let at = drawn * met.unwrap_or(through);
        vector(plane.vector_to_world(at.extend(height)))
    }

    /// The first point of the block on a line that runs along `toward` and goes
    /// through `through`.
    fn first_met(&self, through: DVec2, toward: DVec2) -> Option<DVec2> {
        let [low, high] = self.corners.map(DVec3::truncate);
        let size = low.distance(high);
        // From outside the block on one side to outside it on the other.
        let toward = toward.normalize_or_zero();
        let reach = toward * (size + through.distance((low + high) * 0.5));
        if !reach.is_finite() {
            return None;
        }
        let way = Curve::Line(Line {
            start: (through - reach).to_array(),
            end: (through + reach).to_array(),
        });
        // A line that lies along the way is met where the others join it.
        let crosses = |curve: &&Curve| {
            curve.as_ray().is_none_or(|(_, run)| {
                let run = DVec2::from(run).normalize_or_zero();
                run.perp_dot(toward).abs() > 1e-9
            })
        };
        let tolerance = Tolerance::new((size * 1e-9).max(1e-12));
        self.curves
            .iter()
            .filter(crosses)
            .flat_map(|curve| intersect(&way, curve, tolerance))
            .min_by(|a, b| a.t_a.total_cmp(&b.t_a))
            .map(|met| met.point.into())
    }

    /// Take the landing of its first leader to the block of `ml`, which stays.
    pub fn take_the_landing(&self, ml: &mut MultiLeader) {
        let end = ml.context.block_content_location + self.to_the_landing(ml);
        let root = ml.context.leader_roots.first();
        let Some(along) = root.map(|root| toward_the_text(ml, root)) else {
            return;
        };
        let root = &mut ml.context.leader_roots[0];
        root.direction = along;
        root.connection_point = end - along * root.landing_distance.max(0.0);
        ml.context.content_base_point = end;
    }
}

/// The way the landing of its first leader comes to the block of `ml`: from the left
/// for one without a leader.
fn way_of_the_landing(ml: &MultiLeader) -> Vector3 {
    let root = ml.context.leader_roots.first();
    root.map_or_else(
        || vector(coordinates_of(ml).x),
        |root| toward_the_text(ml, root),
    )
}

/// Whether the block of `ml` is at the base point of its content, where older versions
/// of this program left it as they changed the landing, the style or the block itself.
fn is_at_the_base(ml: &MultiLeader) -> bool {
    ml.context.block_content_location == ml.context.content_base_point
}

/// Where the landing of its first leader asks for the insertion point of the block
/// of `ml`. A block without a leader stays, but for one that an older version left at
/// the base point of its content, which is the end of a landing from the left.
pub fn place_at_the_landing(ml: &MultiLeader, document: &Document) -> Option<Vector3> {
    let by_its_extents = ml.block_connection_type == BlockContentConnectionType::BlockExtents;
    let end = match ml.context.leader_roots.first() {
        Some(root) => landing_end(ml, root, 1.0),
        None if by_its_extents && is_at_the_base(ml) => ml.context.content_base_point,
        None => return None,
    };
    Some(end - BlockOutline::held_by(ml, document)?.to_the_landing(ml))
}

/// The matrix a multileader draws its block with at the place stored for it, row by
/// row, as the format keeps it.
fn matrix(ml: &MultiLeader, document: &Document) -> Option<[f64; 16]> {
    let rows = insert_transform(document, &stored_block(document, ml)?)
        .matrix
        .m;
    Some(std::array::from_fn(|i| rows[i / 4][i % 4]))
}

/// The matrix of a context nobody stored one in.
fn no_matrix() -> [f64; 16] {
    std::array::from_fn(|i| if i % 5 == 0 { 1.0 } else { 0.0 })
}

/// Whether the base point of its content is where a leader meets the block of `ml`,
/// from one side or the other.
fn is_met_at_the_base(ml: &MultiLeader, document: &Document) -> bool {
    let along = way_of_the_landing(ml);
    BlockOutline::held_by(ml, document).is_some_and(|outline| {
        [along, -along].into_iter().any(|toward| {
            let met = ml.context.block_content_location + outline.to_a_landing(ml, toward);
            (met - ml.context.content_base_point).length() < 1e-5
        })
    })
}

/// Whether the place stored for the block of `ml` holds. The format keeps the matrix
/// of the block beside it, which shows what an older version of this program left
/// behind: it changed the size and the turn of a block without its matrix. A matrix
/// that only stands elsewhere says nothing, as other programs too leave it behind when
/// they move a label (measured). The blocks that version placed have none, and stay
/// where it put them as long as their base point is at their side.
pub fn keeps_its_place(ml: &MultiLeader, document: &Document) -> bool {
    let context = &ml.context;
    let stored = &context.transform_matrix;
    if is_at_the_base(ml)
        || context.block_content_handle != ml.block_content_handle
        || context.block_connection_type != ml.block_connection_type
    {
        return false;
    }
    if *stored == no_matrix() {
        return is_met_at_the_base(ml, document);
    }
    let Some(drawn) = matrix(ml, document) else {
        return false;
    };
    // The first three of each row are the turn and the size, the last is the place.
    let sizes = || (0..12).filter(|i| i % 4 != 3);
    let largest = sizes().fold(0.0, |size: f64, i| size.max(drawn[i].abs()));
    sizes().all(|i| (drawn[i] - stored[i]).abs() <= 1e-6 * largest)
}

/// Store what goes with the place of the block of `ml`.
fn store_matrix(ml: &mut MultiLeader, document: &Document) {
    if let Some(matrix) = matrix(ml, document) {
        ml.context.transform_matrix = matrix;
        ml.context.block_content_handle = ml.block_content_handle;
        ml.context.block_connection_type = ml.block_connection_type;
    }
}

/// Put the block of `ml` where the landing of its first leader asks for it, and one
/// without a leader where it is stored. `false` when it holds no block.
pub fn stand_at_the_landing(ml: &mut MultiLeader, document: &Document) -> bool {
    if ml.content_type != LeaderContentType::Block {
        return false;
    }
    if let Some(at) = place_at_the_landing(ml, document) {
        if let Some(root) = ml.context.leader_roots.first() {
            ml.context.content_base_point = landing_end(ml, root, 1.0);
        }
        ml.context.block_content_location = at;
    }
    store_matrix(ml, document);
    true
}

/// Take the landing of its first leader, if it has one, to the block of `ml`, which
/// stays where it is stored.
pub fn take_the_landing(ml: &mut MultiLeader, document: &Document) {
    if let Some(outline) = BlockOutline::held_by(ml, document) {
        outline.take_the_landing(ml);
        store_matrix(ml, document);
    }
}

/// Take its leaders away from the block of `ml`, which stays where it is stored. The
/// base point of its content is then where a leader from the left would end.
pub fn stand_alone(ml: &mut MultiLeader, document: &Document) {
    ml.context.leader_roots.clear();
    if let Some(outline) = BlockOutline::held_by(ml, document) {
        let end = ml.context.block_content_location + outline.to_the_landing(ml);
        ml.context.content_base_point = end;
        store_matrix(ml, document);
    }
}

/// Which way the first leader of a multileader of the drawing comes to its content.
pub fn approach(document: &Document, handle: Handle) -> Option<Vector3> {
    match document.get_entity(handle) {
        Some(EntityType::MultiLeader(ml)) => Some(ml.context.leader_roots.first()?.direction),
        _ => None,
    }
}

/// Take the leader of a balloon that came to it from `came` to its other side, when
/// a drag over its arrowhead turned it round.
pub fn meet_from(document: &mut Document, handle: Handle, came: Option<Vector3>) {
    if approach(document, handle) != came {
        change_in(document, handle, take_the_landing);
    }
}

/// Move the block of `ml` by `step`, with its matrix.
pub fn move_the_block(ml: &mut MultiLeader, step: Vector3) {
    let context = &mut ml.context;
    context.block_content_location = context.block_content_location + step;
    if context.transform_matrix != no_matrix() {
        for (i, by) in [(3, step.x), (7, step.y), (11, step.z)] {
            context.transform_matrix[i] += by;
        }
    }
}

/// Take the matrix of the block of `ml` along with a transform of the multileader.
pub fn take_the_matrix_along(ml: &mut MultiLeader, by: &document::types::Transform) {
    let stored = &mut ml.context.transform_matrix;
    if *stored != no_matrix() {
        let rows = std::array::from_fn(|i| std::array::from_fn(|j| stored[4 * i + j]));
        let matrix = document::types::Matrix4 { m: rows };
        let rows = document::types::Transform { matrix }.then(by).matrix.m;
        *stored = std::array::from_fn(|i| rows[i / 4][i % 4]);
    }
}

/// Follow what a script or a plugin made of `was`: one that changes the block, its size
/// or how it is attached, but not where, leaves that to its landing.
pub fn follow_edit(was: &MultiLeader, ml: &mut MultiLeader, document: &Document) {
    let stays = was.context.block_content_location == ml.context.block_content_location;
    let [asked, asks] = [was, &*ml].map(|ml| place_at_the_landing(ml, document));
    if stays && asked.zip(asks).is_some_and(|(was, is)| was != is) {
        stand_at_the_landing(ml, document);
    }
}

/// Follow the leaders a command gave to `was` or took from it: the block stays where it
/// was drawn, and the first one it is given comes to it.
pub fn follow_leaders(was: &MultiLeader, ml: &mut MultiLeader, document: &Document) {
    let [had, has] = [was, &*ml].map(|ml| ml.context.leader_roots.len());
    if had == has {
        return;
    }
    if let Some(at) = drawn_place(was, document) {
        ml.context.block_content_location = at;
    }
    match (had, has) {
        (0, _) => take_the_landing(ml, document),
        (_, 0) => stand_alone(ml, document),
        _ => store_matrix(ml, document),
    }
}

/// Where the insertion point of the block of `ml` is in the drawing as it is drawn.
fn drawn_place(ml: &MultiLeader, document: &Document) -> Option<Vector3> {
    let insert = block_content_insert(document, ml)?;
    // A reference stores its place in its object coordinates.
    let at = coordinates_of(ml).to_world(dvec(insert.insert_point));
    Some(vector(at))
}

/// Store each block where it is drawn, at each annotation scale, before the drawing is
/// written: other programs go by what is stored.
pub fn store_places_as_drawn(document: &mut Document) {
    let holds_a_block = |entity: &EntityType| match entity {
        EntityType::MultiLeader(ml) if ml.content_type == LeaderContentType::Block => {
            Some(ml.common.handle)
        }
        _ => None,
    };
    let labels: Vec<Handle> = document.entities().filter_map(holds_a_block).collect();
    for label in labels {
        change_at_each_scale(document, label, |ml, document| {
            if keeps_its_place(ml, document) {
                return;
            }
            if let Some(at) = drawn_place(ml, document) {
                ml.context.block_content_location = at;
                store_matrix(ml, document);
            }
        });
    }
}

/// Settle the block of a multileader at each of its annotation scales: they share the
/// block and how it is attached, and not where it is.
pub fn settle_at_each_scale(document: &mut Document, handle: Handle) {
    change_at_each_scale(document, handle, |ml, document| {
        stand_at_the_landing(ml, document);
    });
}

/// Change a multileader of the drawing.
pub fn change_in(
    document: &mut Document,
    handle: Handle,
    change: impl FnOnce(&mut MultiLeader, &Document),
) {
    let Some(EntityType::MultiLeader(was)) = document.get_entity(handle) else {
        return;
    };
    let mut ml = was.clone();
    change(&mut ml, document);
    if ml == *was {
        return;
    }
    if let Some(entity) = document.get_entity_mut(handle) {
        *entity = EntityType::MultiLeader(ml);
    }
}

/// Change a multileader of the drawing at each of its annotation scales.
fn change_at_each_scale(
    document: &mut Document,
    handle: Handle,
    change: impl Fn(&mut MultiLeader, &Document),
) {
    let Some(EntityType::MultiLeader(label)) = document.get_entity(handle) else {
        return;
    };
    let label = label.clone();
    change_in(document, handle, &change);
    change_the_contexts(document, &label, change);
}

/// Change the contexts `label` has for its annotation scales, as `change` changes a
/// multileader that is `label` in all but the context.
pub fn change_the_contexts(
    document: &mut Document,
    label: &MultiLeader,
    change: impl Fn(&mut MultiLeader, &Document),
) {
    let scales = annotation_scales_dict(document, label.common.handle);
    let Some(scales) = scales.and_then(|scales| as_dict(document, scales)) else {
        return;
    };
    let leaves: Vec<Handle> = scales.entries.iter().map(|(_, leaf)| *leaf).collect();
    for leaf in leaves {
        let mut at_scale = label.clone();
        match document.objects.get(&leaf) {
            Some(ObjectType::ObjectContextData(leaf)) => match &leaf.kind {
                ObjectContextKind::MLeader(context) => at_scale.context = context.clone(),
                _ => continue,
            },
            _ => continue,
        }
        change(&mut at_scale, document);
        if let Some(ObjectType::ObjectContextData(leaf)) = document.objects.get_mut(&leaf) {
            leaf.kind = ObjectContextKind::MLeader(at_scale.context);
        }
    }
}

fn members<'a>(document: &'a Document, name: &str) -> impl Iterator<Item = &'a EntityType> {
    let record = document.block_records.get(name);
    let handles = record.into_iter().flat_map(|record| &record.entity_handles);
    handles.filter_map(|&handle| document.get_entity(handle))
}

/// What a block shows of an attribute whose value is constant, which is part of it.
fn constant_text(entity: &EntityType) -> Option<EntityType> {
    let EntityType::AttributeDefinition(definition) = entity else {
        return None;
    };
    let shown = AttributeEntity::from_definition(definition, None);
    let shows = definition.flags.constant && !shown.value.trim().is_empty();
    shows.then_some(EntityType::AttributeEntity(Box::new(shown)))
}

/// What the block `name` holds as lines and curves, in its own coordinates. `within`
/// are the blocks it was reached through: one that holds itself ends there.
fn lines_of<'a>(document: &'a Document, name: &'a str, within: &mut Vec<&'a str>) -> Vec<Curve> {
    if within.contains(&name) {
        return Vec::new();
    }
    within.push(name);
    let mut apart = Vec::new();
    for entity in members(document, name) {
        for curve in lines(document, entity, within) {
            match curve {
                Curve::Polyline(_) => apart.extend(curve.segments()),
                _ => apart.push(curve),
            }
        }
    }
    within.pop();
    apart
}

fn lines<'a>(
    document: &'a Document,
    entity: &'a EntityType,
    within: &mut Vec<&'a str>,
) -> Vec<Curve> {
    let chain = |points: Vec<[f64; 2]>, closed: bool| {
        let vertices = points.into_iter().map(PolylineVertex::straight).collect();
        vec![Curve::Polyline(Polyline { vertices, closed })]
    };
    let boxed = |text: &EntityType| {
        let ([left, bottom, _], [right, top, _]) = entity_bounds_in(document, text);
        chain(
            vec![[left, bottom], [right, bottom], [right, top], [left, top]],
            true,
        )
    };
    let above = |at: Vector3| [at.x, at.y];
    match entity {
        EntityType::Insert(insert) => {
            let to = insert_matrix(document, insert);
            let to = Transform {
                x_axis: [to.x_axis.x, to.x_axis.y].into(),
                y_axis: [to.y_axis.x, to.y_axis.y].into(),
                origin: [to.w_axis.x, to.w_axis.y].into(),
            };
            let nested = lines_of(document, &insert.block_name, within);
            let placed = nested.iter().filter_map(|curve| curve.transformed(&to));
            placed.collect()
        }
        EntityType::Text(_) | EntityType::MText(_) => boxed(entity),
        EntityType::AttributeDefinition(_) => {
            constant_text(entity).map_or(Vec::new(), |text| boxed(&text))
        }
        EntityType::Line(line) => chain(vec![above(line.start), above(line.end)], false),
        EntityType::Solid(solid) => {
            // Its third corner stands over the first one.
            let [first, second, third, fourth] = wcs_corners(solid).map(|[x, y, _]| [x, y]);
            chain(vec![first, second, fourth, third], true)
        }
        EntityType::Face3D(face) => {
            let corners = [
                face.first_corner,
                face.second_corner,
                face.third_corner,
                face.fourth_corner,
            ];
            chain(corners.map(above).to_vec(), true)
        }
        EntityType::Polyline3D(line) => {
            let points = line.vertices.iter().map(|vertex| above(vertex.position));
            chain(points.collect(), line.is_closed())
        }
        _ => entity_curve_xy(entity).into_iter().collect(),
    }
}
