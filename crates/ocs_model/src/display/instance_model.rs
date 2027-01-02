use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use super::wire_model::{TangentGeom, WireModel, WireStyle};

static NEXT_SOURCE_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderInstance {
    pub source_id: u64,
    pub translation: [f64; 3],
}

pub fn next_source_id() -> u64 {
    NEXT_SOURCE_ID.fetch_add(1, Ordering::Relaxed)
}

/// Translated copies of one nested block expansion, kept as a single wire
/// instead of one wire per copied primitive (#1698): the copy is `prototype`
/// moved by `delta`, its draw depths shifted by `depth_delta`. Prototype
/// wires are block-instanced (or stubs themselves), so the GPU draws them
/// from the shared source geometry and CPU users expand them on demand.
#[derive(Debug)]
pub struct InstanceStub {
    pub prototype: Arc<Vec<WireModel>>,
    pub delta: [f64; 3],
    pub depth_delta: f32,
    /// A turn, scale or mirror applied before `delta`, as matrix rows: the
    /// copy is `linear * point + delta`. Only a prototype of plain lines in
    /// its own block coordinates takes one (a highlighted solid's outline,
    /// #1872); `None` is a plain move.
    pub linear: Option<[[f64; 3]; 3]>,
}

/// Whether a prototype wire may be represented by a stub: one the block
/// renderer draws from its source geometry alone (no glyphs, fills or
/// markers of its own), or a stub already.
pub fn stubbable(wire: &WireModel, analytical: bool) -> bool {
    // Kill-switch: `OCS_NO_BLOCK_STUBS` keeps every copy as its own wires.
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *OFF.get_or_init(|| std::env::var("OCS_NO_BLOCK_STUBS").is_ok()) {
        return false;
    }
    wire.stub().is_some()
        || ((wire.render_instance.is_some() || analytical)
            && wire.fill_tris.is_empty()
            && !wire.fill_is_3d
            && wire.point_marker.is_none()
            && (wire.searchable_text.is_empty() || !wire.text_verts.is_empty()))
}

/// The XY box a prototype's wires cover, before any copy's offset.
pub fn prototype_aabb(prototype: &[WireModel]) -> [f32; 4] {
    prototype.iter().fold(
        [
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ],
        |acc, wire| {
            [
                acc[0].min(wire.aabb[0]),
                acc[1].min(wire.aabb[1]),
                acc[2].max(wire.aabb[2]),
                acc[3].max(wire.aabb[3]),
            ]
        },
    )
}

/// A stub wire standing for `prototype` moved by `delta`.
pub fn stub_wire(
    prototype: Arc<Vec<WireModel>>,
    prototype_aabb: [f32; 4],
    delta: [f64; 3],
    depth_delta: f32,
) -> WireModel {
    WireModel {
        aabb: translated_aabb(prototype_aabb, delta),
        style: WireStyle {
            stub: Some(Arc::new(InstanceStub {
                prototype,
                delta,
                depth_delta,
                linear: None,
            })),
            ..Default::default()
        }
        .into_optional(),
        ..Default::default()
    }
}

pub fn translated_aabb(aabb: [f32; 4], delta: [f64; 3]) -> [f32; 4] {
    std::array::from_fn(|index| {
        let value = f64::from(aabb[index]) + delta[index % 2];
        let rounded = value as f32;
        if index < 2 && f64::from(rounded) > value {
            rounded.next_down()
        } else if index >= 2 && f64::from(rounded) < value {
            rounded.next_up()
        } else {
            rounded
        }
    })
}

/// Every wire `wires` stands for, stubs expanded into translated copies
/// named and selected like the stub that holds them.
pub fn expand_stubs(wires: &[WireModel]) -> std::borrow::Cow<'_, [WireModel]> {
    if !wires.iter().any(|wire| wire.stub().is_some()) {
        return std::borrow::Cow::Borrowed(wires);
    }
    let mut out = Vec::with_capacity(wires.len());
    for wire in wires {
        if wire.stub().is_some() {
            expand_stub_into(wire, &mut out);
        } else {
            out.push(wire.clone());
        }
    }
    std::borrow::Cow::Owned(out)
}

/// Whether `wire` shows on a layer `hidden` names, or is drawn through a
/// block reference or dimension on one: a viewport freezing the layer of a
/// reference inside a block hides all it draws.
fn shown_on_a_hidden_layer(wire: &WireModel, hidden: &impl Fn(&str) -> bool) -> bool {
    wire.effective_layer_str().is_some_and(hidden)
        || wire
            .container_layers()
            .iter()
            .any(|layer| hidden(layer.as_ref()))
}

/// Whether `own` holds for `wire` or, through its stub, for a wire of its
/// prototype. `checked` decides a prototype once for all its copies.
fn holds(
    wire: &WireModel,
    own: &dyn Fn(&WireModel) -> bool,
    checked: &mut std::collections::HashMap<*const Vec<WireModel>, bool>,
) -> bool {
    let Some(stub) = wire.stub() else {
        return own(wire);
    };
    let key = Arc::as_ptr(&stub.prototype);
    if let Some(&known) = checked.get(&key) {
        return known;
    }
    let found = stub
        .prototype
        .iter()
        .any(|child| holds(child, own, checked));
    checked.insert(key, found);
    found
}

/// `wires` without the ones shown on a layer `hidden` names, or drawn through
/// a reference on one, through stubs: a stub whose prototype holds such a wire
/// is expanded and filtered, the others are kept as they are. `None` when no
/// wire is on such a layer.
pub fn without_layers(
    wires: &[WireModel],
    hidden: impl Fn(&str) -> bool,
) -> Option<Vec<WireModel>> {
    let own = |wire: &WireModel| shown_on_a_hidden_layer(wire, &hidden);
    // A prototype is shared by every copy of its block: decide it once.
    let mut checked: std::collections::HashMap<*const Vec<WireModel>, bool> =
        std::collections::HashMap::new();
    let touched: Vec<bool> = wires
        .iter()
        .map(|wire| holds(wire, &own, &mut checked))
        .collect();
    if !touched.contains(&true) {
        return None;
    }
    let mut kept = Vec::with_capacity(wires.len());
    for (wire, touched) in wires.iter().zip(touched) {
        if !touched {
            kept.push(wire.clone());
        } else if wire.stub().is_some() {
            let mut copies = Vec::new();
            expand_stub_into(wire, &mut copies);
            kept.extend(copies.into_iter().filter(|copy| !own(copy)));
        }
    }
    Some(kept)
}

/// [`without_layers`] that also leaves out every wire `skip` marks, making
/// one copy of the set where the two steps made two (a viewport freezing a
/// layer copied the whole model twice on every edit). The copy is made in
/// parallel chunks, in order. `None` when nothing is left out.
pub fn without_objects_and_layers(
    wires: &[WireModel],
    skip: &[bool],
    hidden: impl Fn(&str) -> bool,
) -> Option<Vec<WireModel>> {
    use ocs_base::par::prelude::*;
    let own = |wire: &WireModel| shown_on_a_hidden_layer(wire, &hidden);
    let mut checked: std::collections::HashMap<*const Vec<WireModel>, bool> =
        std::collections::HashMap::new();
    // 0 keep, 1 leave out, 2 expand the stub and filter its copies.
    let action: Vec<u8> = wires
        .iter()
        .zip(skip)
        .map(|(wire, &skip)| {
            if skip {
                1
            } else if holds(wire, &own, &mut checked) {
                if wire.stub().is_some() { 2 } else { 1 }
            } else {
                0
            }
        })
        .collect();
    if action.iter().all(|&action| action == 0) {
        return None;
    }
    // The stubs holding a hidden member are few: expand and filter them
    // here, where `hidden` may keep a cache; the plain copies go in parallel.
    let expanded: std::collections::HashMap<usize, Vec<WireModel>> = action
        .iter()
        .enumerate()
        .filter(|(_, &action)| action == 2)
        .map(|(index, _)| {
            let mut copies = Vec::new();
            expand_stub_into(&wires[index], &mut copies);
            copies.retain(|copy| !own(copy));
            (index, copies)
        })
        .collect();
    const CHUNK: usize = 4096;
    let chunks: Vec<Vec<WireModel>> = wires
        .par_chunks(CHUNK)
        .zip(action.par_chunks(CHUNK))
        .enumerate()
        .map(|(chunk, (wires, action))| {
            let mut kept = Vec::with_capacity(wires.len());
            for (offset, (wire, &action)) in wires.iter().zip(action).enumerate() {
                match action {
                    0 => kept.push(wire.clone()),
                    2 => {
                        if let Some(copies) = expanded.get(&(chunk * CHUNK + offset)) {
                            kept.extend(copies.iter().cloned());
                        }
                    }
                    _ => {}
                }
            }
            kept
        })
        .collect();
    Some(chunks.concat())
}

/// [`without_layers`] that keeps every stub a stub: what it copies is filtered
/// once for all the copies, so thousands of references to a block with a
/// member on a hidden layer stay as cheap as they were.
pub fn without_layers_in_copies(
    wires: &[WireModel],
    hidden: impl Fn(&str) -> bool,
) -> Option<Vec<WireModel>> {
    filter_copies(
        wires,
        &|wire| shown_on_a_hidden_layer(wire, &hidden),
        &mut Default::default(),
    )
}

/// The filtered prototypes, by the address of the whole one; `None` for one
/// that holds nothing to leave out.
type FilteredPrototypes =
    std::collections::HashMap<*const Vec<WireModel>, Option<Arc<Vec<WireModel>>>>;

fn filter_copies(
    wires: &[WireModel],
    own: &dyn Fn(&WireModel) -> bool,
    filtered: &mut FilteredPrototypes,
) -> Option<Vec<WireModel>> {
    // Filled from the first wire that changes on.
    let mut kept: Option<Vec<WireModel>> = None;
    for (index, wire) in wires.iter().enumerate() {
        let changed = match wire.stub() {
            None => own(wire).then_some(None),
            Some(stub) => {
                let key = Arc::as_ptr(&stub.prototype);
                let prototype = match filtered.get(&key) {
                    Some(known) => known.clone(),
                    None => {
                        let made = filter_copies(&stub.prototype, own, filtered).map(Arc::new);
                        filtered.insert(key, made.clone());
                        made
                    }
                };
                prototype.map(|prototype| {
                    (!prototype.is_empty()).then(|| copy_of(wire, stub, prototype))
                })
            }
        };
        match changed {
            None => {
                if let Some(kept) = &mut kept {
                    kept.push(wire.clone());
                }
            }
            Some(left) => kept
                .get_or_insert_with(|| wires[..index].to_vec())
                .extend(left),
        }
    }
    kept
}

/// The stub `wire` as a copy of `prototype` in place of its own.
fn copy_of(wire: &WireModel, stub: &InstanceStub, prototype: Arc<Vec<WireModel>>) -> WireModel {
    let mut copy = wire.clone();
    if stub.linear.is_none() {
        copy.aabb = translated_aabb(prototype_aabb(&prototype), stub.delta);
    }
    copy.set_stub(Some(Arc::new(InstanceStub {
        prototype,
        delta: stub.delta,
        depth_delta: stub.depth_delta,
        linear: stub.linear,
    })));
    copy
}

/// Append the translated copies a stub wire stands for.
pub fn expand_stub_into(stub_wire: &WireModel, out: &mut Vec<WireModel>) {
    expand_stub_near_into(stub_wire, None, out);
}

/// `expand_stub_into`, keeping only the copies whose XY box meets `near`
/// (or has no finite box). The test runs on the prototype before anything
/// is cloned, so a block copy under the cursor costs only its wires near
/// the cursor, not the whole block (#1891).
pub fn expand_stub_near_into(
    stub_wire: &WireModel,
    near: Option<[f64; 4]>,
    out: &mut Vec<WireModel>,
) {
    expand_stub_selected_into(stub_wire, near, &|_, _| None, out);
}

/// Expand only the prototype children selected by a conservative spatial query.
/// The selector returns indices in prototype order, or `None` to retain every child.
pub fn expand_stub_selected_into(
    stub_wire: &WireModel,
    near: Option<[f64; 4]>,
    select: &impl Fn(&Arc<Vec<WireModel>>, [f64; 3]) -> Option<Vec<usize>>,
    out: &mut Vec<WireModel>,
) {
    try_expand_stub_selected_into(stub_wire, near, select, out, &mut |_| true);
}

/// Stop a speculative expansion before cloning the first leaf outside the
/// caller's budget. A false result means the output is incomplete.
pub fn try_expand_stub_selected_into(
    stub_wire: &WireModel,
    near: Option<[f64; 4]>,
    select: &impl Fn(&Arc<Vec<WireModel>>, [f64; 3]) -> Option<Vec<usize>>,
    out: &mut Vec<WireModel>,
    accept: &mut impl FnMut(&WireModel) -> bool,
) -> bool {
    let Some(_) = stub_wire.stub() else {
        if !accept(stub_wire) {
            return false;
        }
        out.push(stub_wire.clone());
        return true;
    };
    // Expand nested instances with a *single* translation and allocation per
    // visible leaf. Previously each nesting level cloned and translated every
    // intermediate WireModel (including its vertex arrays), only to discard
    // that intermediate copy on the next recursive call. Tree drawings with
    // many repeated low-poly parts paid the cost at every nesting depth.
    expand_stub_near_recursive(
        stub_wire,
        stub_wire,
        [0.0; 3],
        0.0,
        stub_wire.display_visible,
        near,
        select,
        out,
        accept,
    )
}

#[allow(clippy::too_many_arguments)]
fn expand_stub_near_recursive(
    wire: &WireModel,
    owner: &WireModel,
    offset: [f64; 3],
    depth_offset: f32,
    parent_visible: bool,
    near: Option<[f64; 4]>,
    select: &impl Fn(&Arc<Vec<WireModel>>, [f64; 3]) -> Option<Vec<usize>>,
    out: &mut Vec<WireModel>,
    accept: &mut impl FnMut(&WireModel) -> bool,
) -> bool {
    let Some(stub) = wire.stub() else {
        if !accept(wire) {
            return false;
        }
        let mut copy =
            translated_prototype_wire(wire, &owner.name, offset);
        shift_depth(&mut copy, depth_offset);
        copy.selected = owner.selected;
        copy.display_visible &= parent_visible;
        copy.reference_only |= owner.reference_only;
        out.push(copy);
        return true;
    };
    let offset = [
        offset[0] + stub.delta[0],
        offset[1] + stub.delta[1],
        offset[2] + stub.delta[2],
    ];
    let depth_offset = depth_offset + stub.depth_delta;
    let parent_visible = parent_visible && wire.display_visible;
    if let Some(linear) = stub.linear {
        // Plain lines only (see `InstanceStub::linear`): each point is
        // turned, then moved; no box test, the prototype's box is local.
        for child in stub.prototype.iter() {
            if !accept(child) {
                return false;
            }
            let mut copy = child.clone_with_name(&owner.name);
            let geom = copy.geom_mut();
            let lows = geom.points_low.dense_mut();
            let mut aabb = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
            for (index, point) in geom.points.iter_mut().enumerate() {
                let low = lows.get(index).copied().unwrap_or_default();
                let local: [f64; 3] =
                    std::array::from_fn(|axis| f64::from(point[axis]) + f64::from(low[axis]));
                let placed: [f64; 3] = std::array::from_fn(|row| {
                    let turned: f64 =
                        (0..3).map(|column| linear[row][column] * local[column]).sum();
                    turned + offset[row]
                });
                *point = placed.map(|value| value as f32);
                if let Some(low) = lows.get_mut(index) {
                    *low = std::array::from_fn(|axis| {
                        (placed[axis] - f64::from(point[axis])) as f32
                    });
                }
                aabb = [
                    aabb[0].min(placed[0]),
                    aabb[1].min(placed[1]),
                    aabb[2].max(placed[0]),
                    aabb[3].max(placed[1]),
                ];
            }
            copy.aabb = if aabb[0] <= aabb[2] {
                translated_aabb(aabb.map(|value| value as f32), [0.0; 3])
            } else {
                WireModel::UNBOUNDED_AABB
            };
            shift_depth(&mut copy, depth_offset);
            copy.selected = owner.selected;
            copy.display_visible &= parent_visible;
            copy.reference_only |= owner.reference_only;
            out.push(copy);
        }
        return true;
    }
    let selected = select(&stub.prototype, offset);
    let selected = selected.as_deref();
    let count = selected.map_or(stub.prototype.len(), |indices| indices.len());
    for position in 0..count {
        let child = &stub.prototype[selected.map_or(position, |indices| indices[position])];
        if let Some(query) = near {
            let [x0, y0, x1, y1] = child.aabb.map(f64::from);
            if x0.is_finite()
                && y0.is_finite()
                && x1.is_finite()
                && y1.is_finite()
                && (x1 + offset[0] < query[0]
                    || x0 + offset[0] > query[2]
                    || y1 + offset[1] < query[1]
                    || y0 + offset[1] > query[3])
            {
                continue;
            }
        }
        if !expand_stub_near_recursive(
            child,
            owner,
            offset,
            depth_offset,
            parent_visible,
            near,
            select,
            out,
            accept,
        ) {
            return false;
        }
    }
    true
}

/// Shift a block-local draw depth by `delta`, through a stub as well.
pub fn shift_depth(wire: &mut WireModel, delta: f32) {
    if wire.style.is_none() {
        return;
    }
    let style = wire.style_mut();
    if let Some(depth) = style.depth_override.as_mut() {
        *depth += delta;
    }
    if let Some(stub) = style.stub.as_mut() {
        *stub = Arc::new(InstanceStub {
            prototype: Arc::clone(&stub.prototype),
            delta: stub.delta,
            depth_delta: stub.depth_delta + delta,
            linear: stub.linear,
        });
    }
}

pub fn translated_prototype_wire(
    source: &WireModel,
    name: &str,
    delta: [f64; 3],
) -> WireModel {
    if delta == [0.0, 0.0, 0.0] {
        return source.clone_with_name(name);
    }
    let mut wire = source.clone_with_name(name);
    if let Some(stub) = source.stub() {
        wire.set_stub(Some(Arc::new(InstanceStub {
            prototype: Arc::clone(&stub.prototype),
            delta: [
                stub.delta[0] + delta[0],
                stub.delta[1] + delta[1],
                stub.delta[2] + delta[2],
            ],
            depth_delta: stub.depth_delta,
            linear: stub.linear,
        })));
    }
    if let Some(instance) = wire.render_instance.as_deref_mut() {
        for (moved, delta) in instance.translation.iter_mut().zip(delta) {
            *moved += delta;
        }
    }
    let geom = wire.geom_mut();
    translate_double_single(&mut geom.points, geom.points_low.dense_mut(), delta);
    let delta_f32 = [delta[0] as f32, delta[1] as f32, delta[2] as f32];
    if let Some(extras) = geom.extras.as_deref_mut() {
        translate_double_single(&mut extras.fill_tris, &mut extras.fill_tris_low, delta);
        translate_double_single(&mut extras.pick_tris, &mut extras.pick_tris_low, delta);
        for (point, _) in &mut extras.snap_pts {
            point.x += delta[0];
            point.y += delta[1];
            point.z += delta[2];
        }
        for tangent in &mut extras.tangent_geoms {
            match tangent {
                TangentGeom::Line { p1, p2 } => {
                    for axis in 0..3 {
                        p1[axis] += delta_f32[axis];
                        p2[axis] += delta_f32[axis];
                    }
                }
                TangentGeom::Circle { center, .. } => {
                    for axis in 0..3 {
                        center[axis] += delta_f32[axis];
                    }
                }
                TangentGeom::PlanarCircle { center, .. }
                | TangentGeom::Arc { center, .. }
                | TangentGeom::PlanarEllipse { center, .. } => {
                    for axis in 0..3 {
                        center[axis] += delta[axis];
                    }
                }
            }
        }
    }
    if let Some(marker) = &mut wire.point_marker {
        marker.origin += glam::DVec3::from_array(delta);
    }
    for point in &mut wire.key_vertices {
        point[0] += delta[0];
        point[1] += delta[1];
        point[2] += delta[2];
    }
    wire.map_text_layout(&|p| [p[0] + delta[0], p[1] + delta[1], p[2] + delta[2]]);
    if wire.aabb != WireModel::UNBOUNDED_AABB {
        wire.aabb = translated_aabb(wire.aabb, delta);
    }
    wire
}

#[inline]
fn translate_ds_slice(points: &mut [[f32; 3]], lows: &mut [[f32; 3]], delta: [f64; 3]) {
    for (point, low) in points.iter_mut().zip(lows.iter_mut()) {
        for axis in 0..3 {
            let value = point[axis] as f64 + low[axis] as f64 + delta[axis];
            let high = value as f32;
            point[axis] = high;
            low[axis] = (value - high as f64) as f32;
        }
    }
}

fn translate_double_single(points: &mut [[f32; 3]], lows: &mut Vec<[f32; 3]>, delta: [f64; 3]) {
    if points.is_empty() {
        return;
    }
    if lows.len() != points.len() {
        // Avoid allocating a zero-residual buffer unless some coordinate
        // actually leaves a non-zero double-single remainder after translation.
        if lows.is_empty() {
            let point_count = points.len();
            for (index, point) in points.iter_mut().enumerate() {
                for axis in 0..3 {
                    let value = point[axis] as f64 + delta[axis];
                    let high = value as f32;
                    let rem = (value - high as f64) as f32;
                    point[axis] = high;
                    if rem != 0.0 {
                        lows.resize(point_count, [0.0; 3]);
                        lows[index][axis] = rem;
                        for rest_axis in (axis + 1)..3 {
                            let v = point[rest_axis] as f64 + delta[rest_axis];
                            let h = v as f32;
                            point[rest_axis] = h;
                            lows[index][rest_axis] = (v - h as f64) as f32;
                        }
                        translate_ds_slice(&mut points[index + 1..], &mut lows[index + 1..], delta);
                        return;
                    }
                }
            }
            return;
        }
        lows.resize(points.len(), [0.0; 3]);
    }
    translate_ds_slice(points, lows, delta);
}

#[cfg(test)]
mod nested_stub_perf_tests {
    use super::*;

    #[test]
    fn nested_stub_expands_only_local_leaves_and_combines_transforms() {
        let mut leaf = WireModel {
            name: "original".to_string().into(),
            aabb: [0.0, 0.0, 1.0, 1.0],
            ..Default::default()
        };
        leaf.points = vec![[0.5, 0.5, 0.0]].into();
        leaf.key_vertices = vec![[0.5, 0.5, 0.0]];
        leaf.set_depth_override(Some(4.0));
        leaf.render_instance = Some(Box::new(RenderInstance {
            source_id: 5,
            translation: [0.0; 3],
        }));
        let inner = stub_wire(
            Arc::new(vec![leaf]),
            [0.0, 0.0, 1.0, 1.0],
            [100.0, 50.0, 0.0],
            0.5,
        );
        let mut inner = inner;
        inner.display_visible = false;
        let mut root = stub_wire(
            Arc::new(vec![inner]),
            [100.0, 50.0, 101.0, 51.0],
            [2.0, -10.0, 0.0],
            1.25,
        );
        root.name = "77".to_string().into();
        root.selected = true;

        let near = [101.0, 39.0, 104.0, 42.0];
        let mut result = Vec::new();
        expand_stub_near_into(&root, Some(near), &mut result);
        assert_eq!(result.len(), 1);
        let got = &result[0];
        assert_eq!(got.name, "77");
        assert!(got.selected);
        assert!(!got.display_visible);
        assert_eq!(got.render_instance.as_deref().unwrap().translation, [102.0, 40.0, 0.0]);
        assert_eq!(got.depth_override(), Some(5.75));
        assert!((got.key_vertices[0][0] - 102.5).abs() < 1e-7);
        assert!((got.key_vertices[0][1] - 40.5).abs() < 1e-7);
        assert!((got.points[0][0] - 102.5).abs() < 1e-4);
        assert!((got.points[0][1] - 40.5).abs() < 1e-4);

        result.clear();
        expand_stub_near_into(&root, Some([0.0, 0.0, 1.0, 1.0]), &mut result);
        assert!(
            result.is_empty(),
            "a distant nested block must not materialize"
        );
    }

    #[test]
    fn nonstub_wire_is_untouched_by_near_query() {
        let wire = WireModel {
            name: "plain".to_string().into(),
            ..Default::default()
        };
        let mut result = Vec::new();
        expand_stub_near_into(&wire, Some([100.0, 100.0, 101.0, 101.0]), &mut result);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].name, "plain");
    }
}
