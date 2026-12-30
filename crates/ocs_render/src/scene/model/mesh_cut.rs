//! What the clipped blocks a solid is in leave of it. Its faces, its edges and its outline
//! end where the boundary of a clip and its front and back planes cut them, and nothing
//! closes it there: a clip only takes away. It is cut as its block has it, so the copies of
//! a block that are cut alike share what is left.

use super::mesh_model::{
    CurvedGen, CutSolid, MeshInstanceSource, MeshLodSet, MeshMetrics, MeshModel,
};
use crate::scene::pick::xclip::{Clip, Wall};
use crate::scene::render_graph::InstanceContext;
use crate::scene::{split_f64, split_sum};
use document::types::{Transform, Vector3};
use document::Handle;
use glam::DVec3;
use rustc_hash::{FxHashMap, FxHasher};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// What the clips of a drawing were found to leave of the solids in its blocks.
#[derive(Default)]
pub(in crate::scene) struct CutSolids {
    /// Each clip as it lies in the drawing, by its shape.
    knives: FxHashMap<Vec<u64>, Arc<Knife>>,
    /// Each solid that was cut, by where its geometry lies and how the block has the clips.
    cut: FxHashMap<(usize, Vec<i64>), Option<MeshLodSet>>,
    /// Keeps that geometry where it is.
    whole: Vec<Arc<MeshInstanceSource>>,
}

impl CutSolids {
    /// The solid `set` of a block as the clips of `context` show it where that places it;
    /// `None` when they show nothing of it.
    pub fn shown<'a>(
        &'a mut self,
        set: &'a MeshLodSet,
        context: &InstanceContext,
    ) -> Option<&'a MeshLodSet> {
        if context.clips.is_empty() && context.turned_clips.is_empty() {
            return Some(set);
        }
        let (Some(source), Some(to_block)) = (
            set.instance_source.as_ref(),
            crate::scene::inverse_affine(&context.transform),
        ) else {
            return Some(set);
        };
        let own = box_corners(set);
        let corners = own.map(|at| {
            let at = context.transform.apply(Vector3::new(at.x, at.y, at.z));
            DVec3::new(at.x, at.y, at.z)
        });
        let mut knives = Vec::new();
        for clip in context.clips.iter().chain(&context.turned_clips) {
            let clip = clip.holding(corners);
            if clip.misses(&corners) {
                return None;
            }
            if clip.holds(corners) {
                continue;
            }
            let shape = clip.shape_from(DVec3::ZERO);
            let shape = shape.into_iter().map(f64::to_bits).collect();
            let knife = self
                .knives
                .entry(shape)
                .or_insert_with(|| Arc::new(Knife::new(&clip)));
            knives.push(knife.transformed(&to_block).around(&own)?);
        }
        if knives.is_empty() {
            return Some(set);
        }
        // Copies placed at other coordinates tell their clips apart by rounding alone.
        let size = own
            .iter()
            .fold(0.0, |far: f64, at| far.max(at.abs().max_element()));
        let grid = 1e-9 * size.max(1e-3);
        let walls = knives.iter().flat_map(|knife| knife.parts.iter().flatten());
        let mut shape: Vec<i64> = walls
            .flat_map(|wall| {
                let (inward, from) = wall.place();
                let [x, y, z] = (inward * 1e9).round().as_i64vec3().to_array();
                [x, y, z, (from / grid).round() as i64]
            })
            .collect();
        shape.extend(knives.iter().map(|knife| knife.sides.len() as i64));
        let key = (Arc::as_ptr(source) as usize, shape);
        if !self.cut.contains_key(&key) {
            let left = cut(set, source.handle, &knives, &key.1);
            self.whole.push(Arc::clone(source));
            self.cut.insert(key.clone(), left);
        }
        self.cut.get(&key).and_then(Option::as_ref)
    }
}

/// A clip as what cuts solids.
struct Knife {
    /// What the clip shows, as convex parts.
    parts: Vec<Vec<Wall>>,
    /// The sides of its outline along which an edge does not show: the wall of each, and
    /// those where it begins and ends.
    sides: Vec<[Wall; 3]>,
}

impl Knife {
    fn new(clip: &Clip) -> Self {
        Self {
            parts: clip.parts(),
            sides: clip.hidden_sides(),
        }
    }

    fn transformed(&self, xform: &Transform) -> Self {
        let part = |walls: &Vec<Wall>| walls.iter().map(|wall| wall.transformed(xform)).collect();
        let side = |walls: &[Wall; 3]| walls.map(|wall| wall.transformed(xform));
        Self {
            parts: self.parts.iter().map(part).collect(),
            sides: self.sides.iter().map(side).collect(),
        }
    }

    /// What of it reaches the box of `corners`; `None` when nothing does.
    fn around(mut self, corners: &[DVec3; 8]) -> Option<Self> {
        let past = |wall: &Wall| corners.iter().all(|at| wall.depth(*at) < 0.0);
        self.parts.retain(|walls| !walls.iter().any(past));
        self.sides.retain(|walls| !walls.iter().any(past));
        (!self.parts.is_empty()).then_some(self)
    }

    fn holds(&self, at: DVec3) -> bool {
        self.parts
            .iter()
            .any(|walls| walls.iter().all(|wall| wall.depth(at) >= 0.0))
    }

    /// The stretches of an edge within its parts.
    fn stretches(&self, a: DVec3, b: DVec3) -> Vec<Share> {
        let within = |walls: &Vec<Wall>| {
            let all = Some([0.0, 1.0]);
            walls
                .iter()
                .fold(all, |share, wall| wall.share_inside(a, b, share?))
        };
        joined(self.parts.iter().filter_map(within).collect())
    }

    /// The stretches of an edge that run along a side of the outline and do not show.
    fn along_sides(&self, a: DVec3, b: DVec3) -> Vec<Share> {
        let along = |[side, begins, ends]: &[Wall; 3]| {
            let share = begins.share_inside(a, b, [0.0, 1.0]);
            let share = ends.share_inside(a, b, share.filter(|_| side.carries(a, b))?);
            share
        };
        self.sides.iter().filter_map(along).collect()
    }

    /// The parts of a face that show; the face itself when all of it does.
    fn faces(&self, face: &[Corner]) -> Faces {
        let mut left = Vec::new();
        for walls in &self.parts {
            let depths = |wall: &Wall| {
                face.iter()
                    .filter(|corner| wall.depth(corner.at) >= 0.0)
                    .count()
            };
            if walls.iter().any(|wall| depths(wall) == 0) {
                continue;
            }
            let crossed: Vec<&Wall> = walls
                .iter()
                .filter(|wall| depths(wall) < face.len())
                .collect();
            if crossed.is_empty() {
                return Faces::Whole;
            }
            let part = crossed
                .into_iter()
                .fold(face.to_vec(), |part, wall| cut_face(&part, wall));
            if has_area(&part) {
                left.push(part);
            }
        }
        Faces::Parts(left)
    }
}

/// A stretch of an edge, as shares of the way from its start to its end.
type Share = [f64; 2];

/// Stretches as they come one after the other, those that touch as one.
fn joined(mut shares: Vec<Share>) -> Vec<Share> {
    shares.sort_by(|one, other| one[0].total_cmp(&other[0]));
    let mut joined: Vec<Share> = Vec::with_capacity(shares.len());
    for [from, to] in shares {
        match joined.last_mut() {
            Some(last) if from <= last[1] + 1e-9 => last[1] = last[1].max(to),
            _ => joined.push([from, to]),
        }
    }
    joined
}

/// What two lists of stretches have in common.
fn common(one: &[Share], other: &[Share]) -> Vec<Share> {
    let both = |a: &Share, b: &Share| [a[0].max(b[0]), a[1].min(b[1])];
    let pairs = one
        .iter()
        .flat_map(|a| other.iter().map(move |b| both(a, b)));
    pairs.filter(|[from, to]| to - from > 1e-9).collect()
}

/// What is left between stretches, from the start to the end.
fn between(shares: &[Share]) -> Vec<Share> {
    let starts = [0.0].into_iter().chain(shares.iter().map(|share| share[1]));
    let ends = shares.iter().map(|share| share[0]).chain([1.0]);
    starts.zip(ends).map(|(from, to)| [from, to]).collect()
}

/// The stretches of an edge that all clips show, and those that go along a side of one.
fn cut_edge(knives: &[Knife], a: DVec3, b: DVec3) -> [Vec<[DVec3; 2]>; 2] {
    let all = vec![[0.0, 1.0]];
    let within = knives
        .iter()
        .fold(all, |shown, knife| common(&shown, &knife.stretches(a, b)));
    let along = joined(
        knives
            .iter()
            .flat_map(|knife| knife.along_sides(a, b))
            .collect(),
    );
    [between(&along), along].map(|shares| {
        let place = |[from, to]: Share| [a.lerp(b, from), a.lerp(b, to)];
        common(&within, &shares).into_iter().map(place).collect()
    })
}

enum Faces {
    Whole,
    Parts(Vec<Vec<Corner>>),
}

/// A corner of a face while it is cut.
#[derive(Clone, Copy)]
struct Corner {
    at: DVec3,
    normal: DVec3,
    /// Whether the face ends at a cut from here to the next corner.
    at_cut: bool,
}

/// What a wall leaves of a convex face, with the side it makes there.
fn cut_face(face: &[Corner], wall: &Wall) -> Vec<Corner> {
    let mut left = Vec::with_capacity(face.len() + 1);
    for (corner, next) in face.iter().zip(face.iter().cycle().skip(1)) {
        let (start, end) = (wall.depth(corner.at), wall.depth(next.at));
        if start >= 0.0 {
            left.push(*corner);
        }
        if (start >= 0.0) == (end >= 0.0) {
            continue;
        }
        let share = start / (start - end);
        left.push(Corner {
            at: corner.at.lerp(next.at, share),
            normal: corner.normal.lerp(next.normal, share),
            at_cut: if start >= 0.0 {
                wall.ends
            } else {
                corner.at_cut
            },
        });
    }
    left
}

/// Whether a part of a face is more than what rounding leaves of one that only touches a
/// wall.
fn has_area(face: &[Corner]) -> bool {
    let Some(first) = face.first() else {
        return false;
    };
    let fan = face
        .windows(2)
        .map(|side| (side[0].at - first.at).cross(side[1].at - first.at));
    let size = face.iter().fold(0.0, |size: f64, corner| {
        size.max(corner.at.distance(first.at))
    });
    let nothing = 1e-8 + 1e-12 * first.at.abs().max_element();
    fan.sum::<DVec3>().length() > nothing * size
}

/// The corners of the box of a solid, as large as rounding lets it be: it is kept in
/// single precision.
fn box_corners(set: &MeshLodSet) -> [DVec3; 8] {
    let ([x0, y0, x1, y1], [z0, z1]) = (set.world_aabb, set.z_aabb);
    let low = DVec3::new(x0.into(), y0.into(), z0.into());
    let high = DVec3::new(x1.into(), y1.into(), z1.into());
    let (low, high) = (low - low.abs() * 1.2e-7, high + high.abs() * 1.2e-7);
    std::array::from_fn(|corner| {
        DVec3::from_array(std::array::from_fn(|axis| {
            if corner >> axis & 1 == 0 {
                low[axis]
            } else {
                high[axis]
            }
        }))
    })
}

/// Lines as pairs of ends, in the two halves a mesh keeps its places in.
#[derive(Default)]
struct Lines {
    high: Vec<[f32; 3]>,
    low: Vec<[f32; 3]>,
}

impl Lines {
    fn add(&mut self, ends: [DVec3; 2]) {
        for at in ends {
            let (high, low) = split_f64(at.to_array());
            self.high.push(high);
            self.low.push(low);
        }
    }
}

fn cut(set: &MeshLodSet, handle: Handle, knives: &[Knife], shape: &[i64]) -> Option<MeshLodSet> {
    let whole = set
        .geometry_lods()
        .iter()
        .find(|mesh| !mesh.indices.is_empty())?;
    let (mesh, mut border) = cut_mesh(whole, knives);
    if mesh.indices.is_empty() {
        return None;
    }
    let (edges, edges_low) = set.geometry_edges();
    let end = |i: usize| -> DVec3 {
        split_sum(edges[i], edges_low.get(i).copied().unwrap_or([0.0; 3])).into()
    };
    let own = set.brep_snaps.as_ref().map_or(0, |snaps| snaps.edge_verts);
    let (mut left, mut colors, mut own_left) = (Lines::default(), Vec::new(), 0);
    for i in 0..edges.len() / 2 {
        let (a, b) = (end(2 * i), end(2 * i + 1));
        let [shown, along] = cut_edge(knives, a, b);
        // Where the faces are painted, they end there all the same.
        along.into_iter().for_each(|part| border.add(part));
        for part in shown {
            left.add(part);
            if let Some(color) = set.edge_vert_colors.get(2 * i) {
                colors.extend([*color; 2]);
            }
            own_left += if 2 * i < own { 2 } else { 0 };
        }
    }
    let generators = set
        .instance_source
        .as_ref()
        .map_or(set.curved_gens.as_slice(), |source| {
            source.curved_gens.as_slice()
        });
    let outlines = |generator: &CurvedGen| CurvedGen {
        source: cut_outline(&generator.source, knives),
    };
    let snaps = set.brep_snaps.as_ref().map(|snaps| {
        let mut snaps = snaps.as_ref().clone();
        snaps
            .points
            .retain(|(at, _)| knives.iter().all(|knife| knife.holds((*at).into())));
        snaps.edge_verts = own_left;
        Arc::new(snaps)
    });
    let metrics = MeshMetrics {
        vertices: mesh.verts.len(),
        triangles: mesh.indices.len() / 3,
        surface_area: area_of(&mesh),
        ..set.metrics
    };
    let mut part = MeshLodSet {
        lods: vec![mesh].into(),
        edge_verts: left.high.into(),
        edge_verts_low: left.low.into(),
        edge_vert_colors: colors,
        curved_gens: generators.iter().map(outlines).collect::<Vec<_>>().into(),
        brep_snaps: snaps,
        display_lods: Default::default(),
        complete: false,
        metrics,
        ..set.clone()
    };
    part.recompute_aabb();
    let mut key = FxHasher::default();
    (
        handle.value(),
        shape,
        whole.verts.len(),
        whole.indices.len(),
    )
        .hash(&mut key);
    part.prepare_cut_source(
        handle,
        CutSolid {
            key: key.finish(),
            whole: [
                [set.world_aabb[0], set.world_aabb[1], set.z_aabb[0]],
                [set.world_aabb[2], set.world_aabb[3], set.z_aabb[1]],
            ],
            border: border.high,
            border_low: border.low,
            had_edges: edges.len() >= 2,
        },
    );
    part.instance_color = set.instance_color;
    Some(part)
}

fn area_of(mesh: &MeshModel) -> f64 {
    let at = |vertex: &u32| {
        let vertex = *vertex as usize;
        let low = mesh.verts_low.get(vertex).copied().unwrap_or([0.0; 3]);
        DVec3::from(split_sum(mesh.verts[vertex], low))
    };
    let area = |[a, b, c]: &[u32; 3]| (at(b) - at(a)).cross(at(c) - at(a)).length() * 0.5;
    mesh.indices.as_chunks::<3>().0.iter().map(area).sum()
}

/// The faces of a mesh that are left, and the lines where they end at a cut.
fn cut_mesh(whole: &MeshModel, knives: &[Knife]) -> (MeshModel, Lines) {
    let mut mesh = MeshModel {
        name: whole.name.clone(),
        verts: Vec::new(),
        verts_low: Vec::new(),
        normals: Vec::new(),
        indices: Vec::new(),
        triangle_material_handles: Vec::new(),
        triangle_colors: Vec::new(),
        color: whole.color,
        selected: whole.selected,
    };
    let smooth = whole.normals.len() == whole.verts.len();
    let mut border = Lines::default();
    // Where the vertices of whole faces went.
    let mut kept = vec![u32::MAX; whole.verts.len()];
    for (index, triangle) in whole.indices.as_chunks::<3>().0.iter().enumerate() {
        if triangle
            .iter()
            .any(|vertex| *vertex as usize >= whole.verts.len())
        {
            continue;
        }
        let face = triangle.map(|vertex| {
            let vertex = vertex as usize;
            let low = whole.verts_low.get(vertex).copied().unwrap_or([0.0; 3]);
            let normal = if smooth {
                whole.normals[vertex]
            } else {
                [0.0; 3]
            };
            Corner {
                at: split_sum(whole.verts[vertex], low).into(),
                normal: DVec3::from(normal.map(f64::from)),
                at_cut: false,
            }
        });
        let faces = cut_by_all(&face, knives);
        let mut add = |corners: [u32; 3]| {
            mesh.indices.extend(corners);
            mesh.triangle_material_handles
                .extend(whole.triangle_material_handles.get(index));
            mesh.triangle_colors
                .extend(whole.triangle_colors.get(index));
        };
        match faces {
            Faces::Whole => {
                let corners = triangle.map(|vertex| {
                    let vertex = vertex as usize;
                    if kept[vertex] == u32::MAX {
                        kept[vertex] = mesh.verts.len() as u32;
                        mesh.verts.push(whole.verts[vertex]);
                        mesh.verts_low
                            .push(whole.verts_low.get(vertex).copied().unwrap_or([0.0; 3]));
                        mesh.normals.extend(smooth.then(|| whole.normals[vertex]));
                    }
                    kept[vertex]
                });
                add(corners);
            }
            Faces::Parts(parts) => {
                for part in parts {
                    let first = mesh.verts.len() as u32;
                    for (corner, next) in part.iter().zip(part.iter().cycle().skip(1)) {
                        let (high, low) = split_f64(corner.at.to_array());
                        mesh.verts.push(high);
                        mesh.verts_low.push(low);
                        let normal = corner.normal.normalize_or_zero().as_vec3().to_array();
                        mesh.normals.extend(smooth.then_some(normal));
                        if corner.at_cut {
                            border.add([corner.at, next.at]);
                        }
                    }
                    for k in 2..part.len() as u32 {
                        add([first, first + k - 1, first + k]);
                    }
                }
            }
        }
    }
    (mesh, border)
}

/// The parts of a face that every clip shows.
fn cut_by_all(face: &[Corner], knives: &[Knife]) -> Faces {
    let mut parts: Option<Vec<Vec<Corner>>> = None;
    for knife in knives {
        let Some(before) = parts.take() else {
            if let Faces::Parts(left) = knife.faces(face) {
                parts = Some(left);
            }
            continue;
        };
        let mut left = Vec::new();
        for part in before {
            match knife.faces(&part) {
                Faces::Whole => left.push(part),
                Faces::Parts(parts) => left.extend(parts),
            }
        }
        parts = Some(left);
    }
    parts.map_or(Faces::Whole, Faces::Parts)
}

/// The source of the outline of what is left: every contour of it is one of the whole.
fn cut_outline(
    whole: &super::silhouette::SilhouetteSource,
    knives: &[Knife],
) -> super::silhouette::SilhouetteSource {
    let sides = |ends: [[f64; 3]; 2]| {
        let [a, b] = ends.map(DVec3::from);
        let [shown, along] = cut_edge(knives, a, b);
        let parts = shown.into_iter().chain(along);
        parts.map(|ends| ends.map(|at| at.to_array())).collect()
    };
    let faces = |corners: [([f64; 3], [f64; 3]); 3]| {
        let face = corners.map(|(at, normal)| Corner {
            at: at.into(),
            normal: normal.into(),
            at_cut: false,
        });
        let parts = match cut_by_all(&face, knives) {
            Faces::Whole => return vec![corners],
            Faces::Parts(parts) => parts,
        };
        // The normals stay as long as they come out: scaled to one, the contour would
        // turn a little from where it runs through the whole face.
        let corner = |corner: &Corner| (corner.at.to_array(), corner.normal.to_array());
        let fan = |part: &Vec<Corner>| {
            let triangle = |k: usize| [corner(&part[0]), corner(&part[k - 1]), corner(&part[k])];
            (2..part.len()).map(triangle).collect::<Vec<_>>()
        };
        parts.iter().flat_map(fan).collect()
    };
    whole.cut(sides, faces)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square of 10 by 10 in four faces, with its outline and a line across it as edges.
    fn sheet() -> MeshLodSet {
        let mesh = MeshModel {
            name: "7".into(),
            verts: vec![
                [0.0; 3],
                [10.0, 0.0, 0.0],
                [10.0, 10.0, 0.0],
                [0.0, 10.0, 0.0],
                [5.0, 5.0, 0.0],
            ],
            verts_low: vec![[0.0; 3]; 5],
            normals: vec![[0.0, 0.0, 1.0]; 5],
            indices: vec![0, 1, 4, 1, 2, 4, 2, 3, 4, 3, 0, 4],
            triangle_material_handles: Vec::new(),
            triangle_colors: Vec::new(),
            color: [1.0; 4],
            selected: false,
        };
        let edges = [[0, 1], [1, 2], [2, 3], [3, 0], [0, 2]];
        let edges: Vec<[f32; 3]> = edges.iter().flatten().map(|at| mesh.verts[*at]).collect();
        let mut set = MeshLodSet::from_lods(vec![mesh]);
        set.edge_verts_low = vec![[0.0; 3]; edges.len()].into();
        set.edge_verts = edges.into();
        set.prepare_instance_source(Handle::new(7));
        set
    }

    fn left_of(set: &MeshLodSet, outline: &[[f64; 2]]) -> MeshLodSet {
        let knives = [Knife::new(&Clip::on_plan(outline))];
        cut(set, Handle::new(7), &knives, &[]).expect("a part of it")
    }

    /// An architecture body is given its colour as it is placed, and the edges of a mesh
    /// step back by how far apart they lie: that is measured on what is left.
    #[test]
    fn what_is_left_keeps_its_colour_and_has_its_own_measures() {
        let mut set = sheet();
        set.instance_color = Some([0.2, 0.4, 0.6, 1.0]);
        let left = left_of(
            &set,
            &[[-1.0, -1.0], [4.0, -1.0], [4.0, 11.0], [-1.0, 11.0]],
        );
        assert_eq!(left.display_color(), set.instance_color);
        assert!((set.metrics.surface_area - 100.0).abs() < 1e-6);
        assert!(
            (left.metrics.surface_area - 40.0).abs() < 1e-6,
            "{:?}",
            left.metrics
        );
        let (edges, _) = left.geometry_edges();
        let across = 32.0_f64.sqrt();
        let length: f32 = edges
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[a, b]| glam::Vec3::from(*a).distance((*b).into()))
            .sum();
        assert!(
            (f64::from(length) - (4.0 + 4.0 + 10.0 + across)).abs() < 1e-4,
            "{length}"
        );
    }

    /// A cut in the middle leaves none of its edges: the lines where it ends stand for them.
    #[test]
    fn what_has_no_edges_left_is_found_by_where_it_ends() {
        let set = sheet();
        let left = left_of(&set, &[[1.0, 5.5], [4.0, 5.5], [4.0, 9.0], [1.0, 9.0]]);
        assert!(left.geometry_edges().0.is_empty());
        assert!(left.has_edges());
        let (lines, low) = left.outline_edges();
        assert_eq!(lines.len(), low.len());
        assert!(lines.len() >= 8 && set.outline_edges().0.len() == 10);
    }

    #[test]
    fn stretches_are_joined_and_taken_from_each_other() {
        let along = joined(vec![[0.5, 0.75], [0.0, 0.25], [0.25, 0.375]]);
        assert_eq!(along, [[0.0, 0.375], [0.5, 0.75]]);
        assert_eq!(between(&along), [[0.0, 0.0], [0.375, 0.5], [0.75, 1.0]]);
        assert_eq!(common(&[[0.25, 0.625]], &between(&along)), [[0.375, 0.5]]);
        assert_eq!(
            common(&[[0.25, 0.625]], &along),
            [[0.25, 0.375], [0.5, 0.625]]
        );
        assert_eq!(between(&[]), [[0.0, 1.0]]);
    }
}
