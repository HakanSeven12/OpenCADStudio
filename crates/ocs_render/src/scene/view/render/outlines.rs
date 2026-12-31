//! The edges of solids, drawn as the outline of a highlight.

use super::*;

/// The edges of a solid in its own coordinates: the two ends of each pair,
/// one after the other.
fn local_edge_points(edges: &[[f32; 3]], edges_low: &[[f32; 3]]) -> Vec<[f64; 3]> {
    let mut points = Vec::with_capacity(edges.len());
    for pair_start in (0..edges.len().saturating_sub(1)).step_by(2) {
        for index in [pair_start, pair_start + 1] {
            let high = edges[index];
            let low = edges_low.get(index).copied().unwrap_or([0.0; 3]);
            points.push([
                high[0] as f64 + low[0] as f64,
                high[1] as f64 + low[1] as f64,
                high[2] as f64 + low[2] as f64,
            ]);
        }
    }
    points
}

/// The edge outline of a highlighted solid: its edge pairs as one line broken
/// between pairs, placed by `transform` when the solid is a block's.
pub(super) fn placed_edge_points(
    pairs: &[[f64; 3]],
    transform: Option<&document::types::Transform>,
) -> Vec<[f64; 3]> {
    let mut points = Vec::with_capacity(pairs.len() / 2 * 3);
    for pair in pairs.as_chunks::<2>().0 {
        for local in pair {
            let local = document::types::Vector3::new(local[0], local[1], local[2]);
            let world = transform.map_or(local, |transform| transform.apply(local));
            points.push([world.x, world.y, world.z]);
        }
        points.push([f64::NAN; 3]);
    }
    points
}

/// The edges of each solid geometry, by the step they are thinned for.
type ThinnedEdges = rustc_hash::FxHashMap<(usize, Option<i32>), Arc<Vec<[f64; 3]>>>;

/// The outlines built once per geometry, look and step.
pub(super) type EdgePrototypes = rustc_hash::FxHashMap<(usize, bool, Option<i32>), Arc<Vec<WireModel>>>;

/// How a reference places a solid: its move, and its turn when it has one.
pub(super) type Placement = ([f64; 3], Option<[[f64; 3]; 3]>);

/// What the outlines of one build share: the step of the view's scale they
/// are built for, and the edges of each solid geometry as thinned for a step
/// (see [`crate::scene::outline_detail`]).
pub(super) struct OutlineDetail {
    pub(super) step: Option<i32>,
    pub(super) edges: ThinnedEdges,
}

impl OutlineDetail {
    pub(super) fn new(step: Option<i32>) -> Self {
        Self {
            step,
            edges: rustc_hash::FxHashMap::default(),
        }
    }

    /// The step of the scale `set` shows at: the view's, and what its
    /// reference stretches it by. `None` outlines it in full.
    pub(super) fn step_of(&self, set: &crate::scene::model::mesh_model::MeshLodSet) -> Option<i32> {
        let step = self.step?;
        // The longest a unit of the solid gets where the reference places it.
        let stretch = set.instance_transform.as_ref().map_or(1.0, |transform| {
            let m = &transform.matrix.m;
            (0..3)
                .map(|column| (0..3).map(|row| m[row][column].powi(2)).sum::<f64>())
                .fold(0.0, f64::max)
                .sqrt()
        });
        Some(step + crate::scene::outline_detail::step(stretch)?)
    }

    /// The edges of `set` for the scale of `step`, in its own coordinates.
    /// References of one block share their edges, and so the answer.
    pub(super) fn edges(
        &mut self,
        set: &crate::scene::model::mesh_model::MeshLodSet,
        step: Option<i32>,
    ) -> Arc<Vec<[f64; 3]>> {
        let (edges, edges_low) = set.outline_edges();
        let key = (edges.as_ptr() as usize, step);
        if let Some(found) = self.edges.get(&key) {
            return Arc::clone(found);
        }
        let whole = local_edge_points(edges, edges_low);
        let shown = Arc::new(match step {
            Some(step) => crate::scene::outline_detail::simplified(
                &whole,
                crate::scene::outline_detail::tolerance(step),
            ),
            None => whole,
        });
        self.edges.insert(key, Arc::clone(&shown));
        shown
    }
}

pub(super) fn edge_outline(name: String, points: Vec<[f64; 3]>, tint: [f32; 4], selected: bool) -> WireModel {
    let mut wire = WireModel::solid_f64(name, points, tint, selected);
    wire.line_weight_px = 2.0;
    wire
}

/// The edge outline of a solid that a block reference only moves: the block's
/// own outline, built once for every reference that shares its geometry, and
/// a stub that moves it. The GPU draws such stubs as instances of the one
/// outline, as it draws the references themselves, instead of each reference
/// carrying a copy of every edge point (#1872). A reference that turns,
/// scales or mirrors the solid gives the stub that turn as well. `None` when
/// the solid is not a block's, or its transform is not a placement.
pub(super) fn moved_edge_outline(
    set: &crate::scene::model::mesh_model::MeshLodSet,
    prototypes: &mut EdgePrototypes,
    detail: &mut OutlineDetail,
    level: Option<i32>,
    name: &str,
    tint: [f32; 4],
    selected: bool,
) -> Option<WireModel> {
    let source = set.instance_source.as_ref()?;
    let (delta, linear) = placement(set.instance_transform.as_ref()?)?;
    if set.outline_edges().0.len() < 2 {
        return None;
    }
    let prototype = prototypes
        // The tint follows `selected`, so a hovered and a selected
        // reference of one block each get their own shape; so does each
        // step of scale.
        .entry((Arc::as_ptr(source) as usize, selected, level))
        .or_insert_with(|| {
            let points = placed_edge_points(&detail.edges(set, level), None);
            let mut outline = edge_outline(name.to_string(), points, tint, selected);
            outline.render_instance = Some(Box::new(crate::scene::model::instance_model::RenderInstance {
                source_id: crate::scene::model::instance_model::next_source_id(),
                translation: [0.0; 3],
            }));
            Arc::new(vec![outline])
        });
    let mut stub = WireModel::solid_f64(name.to_string(), Vec::new(), tint, selected);
    stub.line_weight_px = 2.0;
    stub.set_stub(Some(Arc::new(
        crate::scene::model::instance_model::InstanceStub {
            prototype: Arc::clone(prototype),
            delta,
            depth_delta: 0.0,
            linear,
        },
    )));
    Some(stub)
}

/// The move of a placement transform and its turn (scale, mirror) as rows,
/// `None` for a plain move. `None` altogether for a projection or a transform
/// that flattens.
pub(super) fn placement(transform: &document::types::Transform) -> Option<Placement> {
    let m = &transform.matrix.m;
    if m[3] != [0.0, 0.0, 0.0, 1.0] {
        return None;
    }
    let delta = [m[0][3], m[1][3], m[2][3]];
    let rows: [[f64; 3]; 3] =
        std::array::from_fn(|row| std::array::from_fn(|column| m[row][column]));
    if !delta.iter().chain(rows.iter().flatten()).all(|value| value.is_finite()) {
        return None;
    }
    let identity = (0..3).all(|row| {
        (0..3).all(|column| {
            let expected = if row == column { 1.0 } else { 0.0 };
            (rows[row][column] - expected).abs() <= 1e-12
        })
    });
    if identity {
        return Some((delta, None));
    }
    let determinant = glam::DMat3::from_cols_array_2d(&rows).determinant();
    (determinant.abs() > 1e-18).then_some((delta, Some(rows)))
}

/// `inners[slot]` to update, and the slot whose wire arena it draws when that
/// is another one.
pub(super) fn slot_and_owner(
    inners: &mut [crate::scene::pipeline::Pipeline],
    slot: usize,
    owner: Option<usize>,
) -> (&mut crate::scene::pipeline::Pipeline, Option<&crate::scene::pipeline::Pipeline>) {
    match owner {
        Some(owner) if owner < slot => {
            let (head, tail) = inners.split_at_mut(slot);
            (&mut tail[0], Some(&head[owner]))
        }
        Some(owner) if owner > slot => {
            let (head, tail) = inners.split_at_mut(owner);
            (&mut head[slot], Some(&tail[0]))
        }
        _ => (&mut inners[slot], None),
    }
}
