//! What the faces of a plotted view hide.
//!
//! A view that plots in Hidden goes to the page as lines, fills and texts. The
//! screen leaves out what lies behind a face pixel by pixel. Here it is taken out
//! of the lines, the fills, the texts and the pictures themselves, so that each of
//! them ends where the face begins, at any resolution and in every format.

use super::model::hatch_model::HatchModel;
use super::model::image_model::{ImageModel, ImageQuadVertex};
use super::model::mesh_model::MeshLodSet;
use super::model::wire_model::WireModel;
use super::project::PLOT_SAGITTA_OF_VIEWPORT;
use super::project::{clip_polygon_to_depth, clip_polyline_to_depth, facet_sagitta};
use super::wide_lines::{BandLooks, WideLines};
use glam::{DVec2, DVec3};
use ocs_geom::geom2d::{
    area_within, area_without, as_one_ring, joined_areas, signed_area, triangulate_rings,
};
use parry3d_f64::partitioning::{Bvh, BvhBuildStrategy, TraversalAction};
use std::sync::Arc;

mod numbered_boxes;
mod painting;
pub mod section;
mod shaded;

type Ring = Vec<[f64; 2]>;

/// A face turned from the eye by all but this (the sine of the angle) is seen on
/// edge: it hides nothing, and nothing shows of what is drawn on it.
const ON_EDGE: f64 = 1e-6;

/// Beside something this many times as large a length is nothing: a crack between two
/// faces that meet, or how far a line drawn on a face strays from it.
const NOTHING_BESIDE: f64 = 1e-5;

/// Nothing shows through a face with an alpha of this at least.
pub(super) const OPAQUE: f32 = 0.999;

/// How exact a place is, beside how far from the origin it lies: places are kept as
/// two numbers in single precision.
const EXACT: f64 = 1e-13;

/// How far what is drawn on the face of a terrain may stray from it, beside how high the
/// face is. A contour line whose places are given to the millimetre goes under it and
/// over it by as much.
const DRAWN_ON: f64 = 2e-4;
/// The same of a face that slopes against the axes, for all of its slope.
const DRAWN_ON_A_SLOPE: f64 = 2e-3;

/// Where a view puts a point on its page, and how far towards the eye it lies, in
/// units of the page. Straight lines stay straight and flat faces flat, in a
/// perspective too, so what lies before what can be told there.
#[derive(Clone, Copy, Debug)]
pub(super) struct Sight {
    /// The point of the drawing the view looks at, and where that shows.
    pub target: DVec3,
    pub middle: DVec2,
    /// Right, up and towards the eye.
    pub axes: [DVec3; 3],
    /// Units of the page for one of the drawing, at the target.
    pub scale: f64,
    /// How far the eye of a perspective is from the target.
    pub eye: Option<f64>,
    /// The farthest and the nearest from the target, towards the eye, in sight.
    pub depths: [f64; 2],
    /// The longer side of what the page shows; `None` for the Model tab, whose scale
    /// in a plot is not known here.
    pub reach: Option<f64>,
}

impl Sight {
    /// The whole drawing in its own units, seen along `view` with its z upwards. From
    /// above, a point shows at its own x and y.
    pub(super) fn along(view: [f64; 3]) -> Self {
        let eye = DVec3::from(view).normalize_or(DVec3::Z);
        let right = DVec3::Z.cross(eye).normalize_or(DVec3::X);
        Self {
            target: DVec3::ZERO,
            middle: DVec2::ZERO,
            axes: [right, eye.cross(right), eye],
            scale: 1.0,
            eye: None,
            depths: [f64::NEG_INFINITY, f64::INFINITY],
            reach: None,
        }
    }

    fn depth(&self, at: DVec3) -> f64 {
        (at - self.target).dot(self.axes[2])
    }

    fn in_sight(&self, at: DVec3) -> bool {
        let depth = self.depth(at);
        depth >= self.depths[0] && depth <= self.depths[1]
    }

    fn place(&self, at: DVec3) -> DVec3 {
        let from = at - self.target;
        let [x, y, z] = self.axes.map(|axis| from.dot(axis));
        let nearer = self.eye.map_or(1.0, |eye| eye / (eye - z));
        DVec3::new(x, y, z) * (nearer * self.scale) + self.middle.extend(0.0)
    }

    /// The point of the line from `a` to `b` that shows at a share of it on the page.
    fn between(&self, a: DVec3, b: DVec3, share: f64) -> DVec3 {
        let share = match self.eye {
            // Nearer the eye, as much of the line takes more of the page.
            Some(eye) => {
                let (from_a, from_b) = (eye - self.depth(a), eye - self.depth(b));
                share * from_a / (from_b - share * (from_b - from_a))
            }
            None => share,
        };
        a.lerp(b, share)
    }

    /// The point of the drawing that [`Self::place`] puts at `placed`.
    fn point_at(&self, placed: DVec3) -> DVec3 {
        let from = (placed - self.middle.extend(0.0)) / self.scale;
        let from = from / self.eye.map_or(1.0, |eye| (eye + from.z) / eye);
        let [right, up, eye] = self.axes;
        self.target + right * from.x + up * from.y + eye * from.z
    }

    /// Triangles without what of them lies beside or behind the eye of a perspective,
    /// which has no place on the page.
    fn before_the_eye(&self, corners: Vec<DVec3>) -> Vec<DVec3> {
        let nearest = self.depths[1];
        if self.eye.is_none() || corners.iter().all(|at| self.depth(*at) <= nearest) {
            return corners;
        }
        let mut left = Vec::with_capacity(corners.len());
        for triangle in corners.as_chunks::<3>().0 {
            let deep = triangle.map(|at| (at, self.depth(at)));
            let part = clip_polygon_to_depth(&deep, f64::NEG_INFINITY, nearest);
            for i in 1..part.len().saturating_sub(1) {
                left.extend([part[0], part[i], part[i + 1]]);
            }
        }
        left
    }

    /// A ring of the drawing on the page: what is in sight of it.
    fn place_ring(&self, ring: &[DVec3]) -> Vec<DVec3> {
        if ring.iter().all(|at| self.in_sight(*at)) {
            return ring.iter().map(|at| self.place(*at)).collect();
        }
        let deep: Vec<_> = ring.iter().map(|at| (*at, self.depth(*at))).collect();
        let [back, front] = self.depths;
        clip_polygon_to_depth(&deep, back, front)
            .into_iter()
            .map(|at| self.place(at))
            .collect()
    }
}

/// Something flat on the page: a point of it, and the way it faces the eye.
#[derive(Clone, Copy, Debug)]
struct Flat {
    at: DVec3,
    normal: DVec3,
}

impl Flat {
    /// `None` without an area, and seen on edge.
    fn through([a, b, c]: [DVec3; 3]) -> Option<Self> {
        let normal = (b - a).cross(c - a).try_normalize()?;
        let normal = if normal.z < 0.0 { -normal } else { normal };
        (normal.z > ON_EDGE).then_some(Self { at: a, normal })
    }

    /// The plane of points that lie in one: through the first, the farthest from it
    /// and the farthest from the line between them.
    fn of(points: &[DVec3]) -> Option<Self> {
        let mut finite = points.iter().copied().filter(|point| point.is_finite());
        let a = finite.next()?;
        let farthest = |from: &dyn Fn(DVec3) -> f64| {
            let finite = points.iter().copied().filter(|point| point.is_finite());
            finite.max_by(|p, q| from(*p).total_cmp(&from(*q)))
        };
        let b = farthest(&|point| point.distance_squared(a))?;
        let along = (b - a).try_normalize()?;
        let c = farthest(&|point| (point - a).reject_from_normalized(along).length_squared())?;
        let wide = (c - a).reject_from_normalized(along).length();
        (wide > 1e-6 * a.distance(b))
            .then(|| Self::through([a, b, c]))
            .flatten()
    }

    /// How far before it a point lies, square to it; behind it, less than nothing.
    fn before(&self, point: DVec3) -> f64 {
        (point - self.at).dot(self.normal)
    }

    /// How near the eye it is where it shows at `at`.
    fn depth_at(&self, at: DVec2) -> f64 {
        let away = at - self.at.truncate();
        self.at.z - away.dot(self.normal.truncate()) / self.normal.z
    }

    /// The point of it that shows at `at`.
    fn point_at(&self, at: [f64; 2]) -> DVec3 {
        let at = DVec2::from(at);
        at.extend(self.depth_at(at))
    }
}

/// A face that hides what lies behind it, on the page.
struct Cover {
    /// Which of the faces of the drawing it is.
    of: usize,
    /// Anticlockwise there.
    corners: [DVec3; 3],
    face: Flat,
    /// An edge no deeper than this behind the face lies on it: on the curved surface a
    /// flat face stands for, or too near it to tell on the page.
    slack: f64,
    /// The same of what is drawn: lines, texts and fills.
    slack_for_drawn: f64,
}

/// A face of the drawing.
struct Face {
    corners: [DVec3; 3],
    /// How far it strays from the curved surface it stands for.
    stray: f64,
    /// It is a 3D face or part of a mesh, as a terrain is, and not of a solid.
    loose: bool,
}

impl Cover {
    /// The stretch of the line from `a` to `b` that the face hides, as shares of it: one
    /// no deeper than `slack` lies on it. `fine` is a length that is nothing even to the
    /// ends of the stretch.
    fn hides(&self, a: DVec3, b: DVec3, slack: f64, fine: f64) -> Option<[f64; 2]> {
        let mut stretch = [0.0_f64, 1.0_f64];
        let mut keep_above_zero = |at_a: f64, at_b: f64| {
            if at_a <= 0.0 && at_b <= 0.0 {
                stretch = [1.0, 0.0];
            } else if at_a < 0.0 {
                stretch[0] = stretch[0].max(at_a / (at_a - at_b));
            } else if at_b < 0.0 {
                stretch[1] = stretch[1].min(at_a / (at_a - at_b));
            }
        };
        let [p, q, r] = self.corners.map(DVec3::truncate);
        for (from, to) in [(p, q), (q, r), (r, p)] {
            // A hair wider, or a line along the side two faces share is behind neither.
            let hair = fine * from.distance(to);
            let inside = |at: DVec3| (to - from).perp_dot(at.truncate() - from) + hair;
            keep_above_zero(inside(a), inside(b));
        }
        let (deep_a, deep_b) = (-self.face.before(a), -self.face.before(b));
        keep_above_zero(deep_a - fine, deep_b - fine);
        let [from, to] = stretch;
        let deep_at = |share: f64| deep_a + (deep_b - deep_a) * share;
        // Hidden from where it goes behind the face, once it goes clear of it.
        (to > from && deep_at(from).max(deep_at(to)) > slack).then_some(stretch)
    }

    /// The part of the face that shows before something flat, within the box from
    /// `lo` to `hi`.
    fn before(&self, flat: &Flat, lo: DVec2, hi: DVec2, fine: f64) -> Option<Ring> {
        let mut part = self.corners.to_vec();
        for (axis, limit, sense) in [
            (0, lo.x, 1.0),
            (0, hi.x, -1.0),
            (1, lo.y, 1.0),
            (1, hi.y, -1.0),
        ] {
            part = part_above_zero(&part, |at| (at[axis] - limit) * sense);
        }
        let nearest = part.iter().map(|at| flat.before(*at)).fold(0.0, f64::max);
        if nearest <= self.slack_for_drawn {
            return None;
        }
        let part = part_above_zero(&part, |at| flat.before(at) - fine);
        (part.len() >= 3).then(|| part.iter().map(|at| at.truncate().to_array()).collect())
    }
}

/// The part of a convex ring where `side`, which goes evenly, is above zero.
fn part_above_zero(ring: &[DVec3], side: impl Fn(DVec3) -> f64) -> Vec<DVec3> {
    let mut part = Vec::with_capacity(ring.len() + 1);
    for (i, &a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        let (at_a, at_b) = (side(a), side(b));
        if at_a >= 0.0 {
            part.push(a);
        }
        if (at_a < 0.0) != (at_b < 0.0) {
            part.push(a.lerp(b, at_a / (at_a - at_b)));
        }
    }
    part
}

fn box_of(points: impl IntoIterator<Item = DVec2>) -> Option<(DVec2, DVec2)> {
    let none = (DVec2::INFINITY, DVec2::NEG_INFINITY);
    let (lo, hi) = points
        .into_iter()
        .filter(|point| point.is_finite())
        .fold(none, |(lo, hi), point| (lo.min(point), hi.max(point)));
    (lo.x <= hi.x).then_some((lo, hi))
}

fn box_of_rings(rings: &[Ring]) -> Option<(DVec2, DVec2)> {
    box_of(rings.iter().flatten().map(|at| DVec2::from(*at)))
}

/// Whether the line from `a` to `b` meets the box from `lo` to `hi`.
fn line_meets_box(a: DVec2, b: DVec2, lo: DVec2, hi: DVec2) -> bool {
    if a.max(b).cmplt(lo).any() || a.min(b).cmpgt(hi).any() {
        return false;
    }
    // Not with the whole box on one side of the line.
    let across = (b - a).perp();
    let half = (hi - lo) * 0.5;
    across.dot(lo + half - a).abs() <= across.abs().dot(half)
}

/// Runs of a line that are left of it, with where each point was: the number of the
/// point before it and the share of the way to the next.
#[derive(Default)]
struct Run {
    points: Vec<DVec3>,
    places: Vec<(usize, f64)>,
    /// The first point of the unbroken line it was part of.
    line_start: usize,
}

impl Run {
    /// What a value given for each point of the whole line is at those of the run.
    fn values(&self, of_points: &[f32]) -> Vec<f32> {
        let value = |&(i, share): &(usize, f64)| {
            let from = of_points[i];
            match of_points.get(i + 1) {
                Some(to) if share > 0.0 => from + (to - from) * share as f32,
                _ => from,
            }
        };
        self.places.iter().map(value).collect()
    }
}

/// The faces of a view that hide what lies behind them.
pub(super) struct Hiding {
    sight: Sight,
    covers: Vec<Cover>,
    /// The covers by their boxes on the page, once it is asked for.
    tree: std::sync::OnceLock<Bvh>,
    /// A length that does not show on the page.
    nothing: f64,
    /// A length that is nothing even beside that one: about how exact a place is.
    fine: f64,
    /// The outline of what the page shows, where it has one.
    pub window: Option<Ring>,
    /// The length on the page of a unit of a linetype.
    pub pattern_scale: f64,
}

impl Hiding {
    /// The faces of `meshes`, those that are seen through only with `all`, and the 3D
    /// faces `wires` fill, as `sight` shows them. `None` without a face.
    pub(super) fn new<'a>(
        sight: Sight,
        meshes: impl IntoIterator<Item = &'a Arc<MeshLodSet>>,
        all: bool,
        wires: impl IntoIterator<Item = &'a WireModel>,
    ) -> Option<Self> {
        let mut faces: Vec<Face> = Vec::new();
        for set in meshes {
            let mut own = Vec::new();
            faces_of_mesh(set, &mut own);
            let hides = |triangle: usize| all || set.face_look(triangle).1[3] >= OPAQUE;
            let own = own.into_iter().enumerate();
            faces.extend(own.filter(|(triangle, _)| hides(*triangle)).map(|(_, face)| face));
        }
        for wire in wires {
            let corners = (0..wire.fill_tris.len()).map(|i| fill_corner(wire, i));
            let corners: Vec<DVec3> = corners.collect();
            faces.extend(corners.as_chunks::<3>().0.iter().map(|corners| Face {
                corners: *corners,
                stray: 0.0,
                loose: true,
            }));
        }
        Self::of(sight, &faces)
    }

    /// `faces` as `sight` shows them.
    fn of(sight: Sight, faces: &[Face]) -> Option<Self> {
        let finite = |face: &Face| face.corners.iter().all(|corner| corner.is_finite());
        // Not by the size of it all: one solid lost near the origin, in a drawing at the
        // coordinates of a survey, would make tens of metres nothing.
        let corners = faces.iter().filter(|face| finite(face));
        let far = corners
            .flat_map(|face| &face.corners)
            .map(|corner| corner.abs().max_element())
            .fold(0.0, f64::max);
        let shows = sight.reach.map(|reach| reach * PLOT_SAGITTA_OF_VIEWPORT);
        let fine = (far * EXACT * sight.scale).max(shows.unwrap_or(0.0) * 0.01);
        let nothing = shows.unwrap_or(0.0).max(10.0 * fine);

        let mut covers = Vec::with_capacity(faces.len());
        for (index, of) in faces.iter().enumerate().filter(|(_, face)| finite(face)) {
            let placed = sight.place_ring(&of.corners);
            let drawn_on_it = if of.loose { drawn_on(&of.corners) } else { 0.0 };
            for i in 1..placed.len().saturating_sub(1) {
                let [a, b, c] = [placed[0], placed[i], placed[i + 1]];
                let Some(face) = Flat::through([a, b, c]) else {
                    continue;
                };
                let turned = (b - a).truncate().perp_dot((c - a).truncate()) < 0.0;
                let corners = if turned { [a, c, b] } else { [a, b, c] };
                let near = shows.unwrap_or_else(|| longest_side(&corners) * NOTHING_BESIDE);
                let slack = (2.0 * of.stray * sight.scale).max(nothing).max(near);
                covers.push(Cover {
                    of: index,
                    corners,
                    face,
                    slack,
                    slack_for_drawn: slack.max(drawn_on_it * sight.scale),
                });
            }
        }
        if covers.is_empty() {
            return None;
        }
        Some(Self {
            sight,
            covers,
            tree: std::sync::OnceLock::new(),
            nothing,
            fine,
            window: None,
            pattern_scale: 1.0,
        })
    }

    fn tree(&self) -> &Bvh {
        self.tree.get_or_init(|| {
            let boxes: Vec<_> = self
                .covers
                .iter()
                .map(|cover| {
                    let [a, b, c] = cover.corners;
                    let vector = |at: DVec3| parry3d_f64::math::Vector::new(at.x, at.y, at.z);
                    parry3d_f64::bounding_volume::Aabb::new(
                        vector(a.min(b).min(c)),
                        vector(a.max(b).max(c)),
                    )
                })
                .collect();
            Bvh::from_leaves(BvhBuildStrategy::Binned, &boxes)
        })
    }

    /// Gives `each` the covers whose box on the page `meets`, but for those wholly
    /// farther from the eye than `depth`.
    fn search(
        &self,
        depth: f64,
        meets: impl Fn(DVec2, DVec2) -> bool,
        mut each: impl FnMut(&Cover),
    ) {
        self.tree().traverse(|node| {
            let (lo, hi) = (node.mins(), node.maxs());
            if hi.z <= depth || !meets(DVec2::new(lo.x, lo.y), DVec2::new(hi.x, hi.y)) {
                return TraversalAction::Prune;
            }
            if let Some(cover) = node.leaf_data().and_then(|i| self.covers.get(i as usize)) {
                each(cover);
            }
            TraversalAction::Continue
        });
    }

    /// The stretches of the line from `a` to `b` on the page that no face hides, as
    /// shares of it. `slack` tells how deep behind a face it still lies on it, or that the
    /// face does not count.
    fn shown(&self, a: DVec3, b: DVec3, slack: impl Fn(&Cover) -> Option<f64>) -> Vec<[f64; 2]> {
        let (from, to) = (a.truncate(), b.truncate());
        let mut hidden: Vec<[f64; 2]> = Vec::new();
        self.search(
            a.z.min(b.z),
            |lo, hi| line_meets_box(from, to, lo, hi),
            |cover| {
                let stretch = slack(cover).and_then(|slack| cover.hides(a, b, slack, self.fine));
                hidden.extend(stretch);
            },
        );
        if hidden.is_empty() {
            return vec![[0.0, 1.0]];
        }
        hidden.sort_unstable_by(|p, q| p[0].total_cmp(&q[0]));
        // A line too short to show, or seen from its end, shows whole or not at all.
        let length = from.distance(to);
        let dot = length <= self.nothing;
        let least = if dot { 1e-9 } else { self.nothing / length };
        let mut shown = Vec::new();
        let (mut from, mut reached) = (0.0_f64, 0.0_f64);
        for [start, end] in hidden.into_iter().chain([[1.0, f64::INFINITY]]) {
            // A crack between two faces that meet is not a part that shows, nor is as
            // little at the end of the line.
            let before = if reached > 0.0 {
                reached - from
            } else {
                f64::INFINITY
            };
            let crack = before.min(end - start) * NOTHING_BESIDE;
            if start - reached > least.max(crack) {
                shown.push([reached, start]);
                from = start;
            }
            reached = reached.max(end);
        }
        if dot && !shown.is_empty() {
            return vec![[0.0, 1.0]];
        }
        shown
    }

    /// Adds to `out` the pieces of an edge of a mesh that no face hides, each as its
    /// ends and a pen-up. `through` is the smooth face an outline runs through.
    /// Neither it nor a face beside it hides the outline: the surface turns away
    /// from the eye there, the next flat face not yet.
    pub(super) fn edge_parts(
        &self,
        a: [f64; 3],
        b: [f64; 3],
        through: Option<[[f64; 3]; 3]>,
        out: &mut Vec<[f64; 3]>,
    ) {
        let through = through.map(|face| face.map(|corner| self.sight.place(corner.into())));
        let beside = |cover: &Cover| {
            through.is_some_and(|face| {
                // The corner two faces share may have been worked out for each.
                let near = self.nothing.max(longest_side(&face) * NOTHING_BESIDE);
                let mut pairs = cover
                    .corners
                    .iter()
                    .flat_map(|a| face.iter().map(move |b| (a, b)));
                pairs.any(|(a, b)| a.distance(*b) <= near)
            })
        };
        self.parts(a, b, |cover| (!beside(cover)).then_some(cover.slack), out);
    }

    /// Adds to `out` the pieces of a line of the drawing that no face hides, each as its
    /// ends and a pen-up. `slack` is as in [`Self::shown`].
    fn parts(
        &self,
        a: [f64; 3],
        b: [f64; 3],
        slack: impl Fn(&Cover) -> Option<f64>,
        out: &mut Vec<[f64; 3]>,
    ) {
        let mut ends = vec![DVec3::from(a), DVec3::from(b)];
        if !ends.iter().all(|end| end.is_finite()) {
            return;
        }
        if !ends.iter().all(|end| self.sight.in_sight(*end)) {
            let deep: Vec<_> = ends
                .iter()
                .map(|end| (*end, self.sight.depth(*end)))
                .collect();
            let [back, front] = self.sight.depths;
            ends = clip_polyline_to_depth(&deep, back, front);
        }
        let [a, b] = ends[..] else {
            return;
        };
        let (from, to) = (self.sight.place(a), self.sight.place(b));
        for [start, end] in self.shown(from, to, slack) {
            let start = if start == 0.0 {
                a
            } else {
                self.sight.between(a, b, start)
            };
            let end = if end == 1.0 {
                b
            } else {
                self.sight.between(a, b, end)
            };
            out.extend([start.to_array(), end.to_array(), [f64::NAN; 3]]);
        }
    }

    /// The parts of a line of the drawing that no face hides.
    pub(super) fn line_parts(&self, [a, b]: [[f64; 3]; 2]) -> Vec<[[f64; 3]; 2]> {
        let mut out = Vec::new();
        self.parts(a, b, |cover| Some(cover.slack_for_drawn), &mut out);
        out.as_chunks::<3>()
            .0
            .iter()
            .map(|[start, end, _]| [*start, *end])
            .collect()
    }

    fn hides_point(&self, at: DVec3) -> bool {
        self.sight.in_sight(at) && {
            let at = self.sight.place(at);
            self.shown(at, at, |cover| Some(cover.slack_for_drawn))
                .is_empty()
        }
    }

    /// The faces that show before something flat within the box from `lo` to `hi`, as
    /// pieces of the page. Those `beside` is true for do not count.
    fn before(
        &self,
        flat: &Flat,
        (lo, hi): (DVec2, DVec2),
        beside: impl Fn(&Cover) -> bool,
    ) -> Vec<Ring> {
        let corners = [lo, hi, DVec2::new(lo.x, hi.y), DVec2::new(hi.x, lo.y)];
        let depth = corners
            .map(|at| flat.depth_at(at))
            .into_iter()
            .fold(f64::INFINITY, f64::min);
        let meets = |a: DVec2, b: DVec2| a.cmple(hi).all() && b.cmpge(lo).all();
        let mut pieces = Vec::new();
        self.search(depth, meets, |cover| {
            pieces.extend(
                cover
                    .before(flat, lo, hi, self.fine)
                    .filter(|_| !beside(cover)),
            );
        });
        pieces
    }

    /// Whether what a ring goes round is wide enough to show.
    fn shows(&self, ring: &[[f64; 2]]) -> bool {
        let sides = ring.iter().zip(ring.iter().cycle().skip(1));
        let around: f64 = sides
            .map(|(a, b)| DVec2::from(*a).distance(DVec2::from(*b)))
            .sum();
        // No wider than this, or than a crack between two faces as long as it. A wide
        // line may be very long.
        let least = self.nothing.max(0.05 * around * NOTHING_BESIDE);
        signed_area(ring).abs() > 0.5 * around * least
    }

    /// Without the rings too narrow to show.
    fn that_show(&self, mut rings: Vec<Ring>) -> Vec<Ring> {
        rings.retain(|ring| self.shows(ring));
        rings
    }

    /// What is left of the area that `parts` of `flat` cover together, all wound
    /// anticlockwise, once the faces before it have taken theirs: it may be nothing.
    /// `None` when they take nothing. The faces `beside` is true for do not count.
    fn cut(
        &self,
        parts: &[Ring],
        flat: &Flat,
        beside: impl Fn(&Cover) -> bool,
    ) -> Option<Vec<Ring>> {
        self.cut_by(parts, &self.before(flat, box_of_rings(parts)?, beside))
    }

    /// [`Self::cut`] by what lies before `parts`, as pieces of the page.
    fn cut_by(&self, parts: &[Ring], pieces: &[Ring]) -> Option<Vec<Ring>> {
        if pieces.is_empty() {
            return None;
        }
        let area = joined_areas(parts);
        if self.that_show(area_within(&area, pieces)).is_empty() {
            return None;
        }
        Some(self.that_show(area_without(&area, pieces)))
    }

    /// The faces that show before a fill, as pieces of the page.
    pub(super) fn before_fill(&self, fill: &HatchModel) -> Vec<Ring> {
        let [x, y] = fill.world_origin;
        let outline = fill.world_outline();
        let mut placed = Vec::with_capacity(outline.len());
        for ring in outline.split(|at| !at[0].is_finite() || !at[1].is_finite()) {
            let ring: Vec<_> = ring
                .iter()
                .map(|at| DVec3::from(*at) + DVec3::new(x, y, 0.0))
                .collect();
            placed.extend(self.sight.place_ring(&ring));
        }
        match (
            Flat::of(&placed),
            box_of(placed.iter().map(|at| at.truncate())),
        ) {
            (Some(flat), Some(limits)) => self.before(&flat, limits, |_| false),
            _ => Vec::new(),
        }
    }

    /// Takes what the faces hide out of a fill of the plan, whose page is the
    /// drawing. `false` when none of it is left.
    pub(super) fn cut_plan_fill(&self, fill: &mut HatchModel) -> bool {
        let pieces = self.before_fill(fill);
        if pieces.is_empty() {
            return true;
        }
        let [x, y] = fill.world_origin;
        let rings: Vec<Ring> = fill
            .boundary
            .split(|at| !at[0].is_finite() || !at[1].is_finite())
            .map(|ring| {
                ring.iter()
                    .map(|at| [x + f64::from(at[0]), y + f64::from(at[1])])
                    .collect()
            })
            .filter(|ring: &Ring| ring.len() >= 3)
            .collect();
        if self.that_show(area_within(&rings, &pieces)).is_empty() {
            return true;
        }
        let left = self.that_show(area_without(&rings, &pieces));
        // The colours of a gradient stay where they were.
        fill.keep_gradient_box(None);
        let height = fill.plane_height();
        let mut boundary: Vec<[f32; 2]> = Vec::new();
        for ring in &left {
            if !boundary.is_empty() {
                boundary.push([f32::NAN; 2]);
            }
            let first = ring.first().into_iter();
            boundary.extend(
                ring.iter()
                    .chain(first)
                    .map(|at| [(at[0] - x) as f32, (at[1] - y) as f32]),
            );
        }
        let in_plane = fill.fill_plane.map(|plane| {
            let (origin, across, up) = (
                DVec3::from(plane.origin),
                DVec3::from(plane.x_axis),
                DVec3::from(plane.y_axis),
            );
            let in_plane = |at: &[f32; 2]| {
                let at_height = f64::from(height(*at));
                let from =
                    DVec3::new(x + f64::from(at[0]), y + f64::from(at[1]), at_height) - origin;
                [from.dot(across) as f32, from.dot(up) as f32]
            };
            boundary.iter().map(in_plane).collect()
        });
        match in_plane {
            Some(in_plane) => fill.set_cut_outline(boundary, in_plane),
            None => fill.boundary = Arc::new(boundary),
        }
        fill.boundary_wcs = None;
        (
            fill.boundary_exterior,
            fill.boundary_sources,
            fill.boundary_paths,
        ) = (None, None, None);
        !left.is_empty()
    }

    /// Takes what the faces hide out of a picture. `false` when none of it is left.
    pub(super) fn cut_image(&self, image: &mut ImageModel) -> bool {
        let placed = self.sight.place_ring(&picture_corners(image));
        let Some(flat) = Flat::of(&placed) else {
            return true;
        };
        let point = |at: &[f64; 2]| self.sight.point_at(flat.point_at(*at));
        let mut verts = Vec::new();
        for triangle in image.verts.as_chunks::<3>().0 {
            let ring = triangle.map(|vertex| joined(vertex.pos, vertex.pos_low));
            let past_the_eye = !ring.iter().all(|at| self.sight.in_sight(*at));
            let ring = anticlockwise(&self.sight.place_ring(&ring));
            match self.cut(std::slice::from_ref(&ring), &flat, |_| false) {
                None if !past_the_eye => verts.extend(triangle),
                left => {
                    let corner = picture_corner(triangle);
                    let left = left.unwrap_or_else(|| vec![ring]);
                    verts.extend(filled(&left).iter().map(|at| corner(point(at))));
                }
            }
        }
        image.verts = verts;
        !image.verts.is_empty()
    }

    /// Takes what the faces hide out of `wires`: their lines, fills and texts. The
    /// fills of the 3D faces stay as they are. They are drawn by the objects of
    /// `document`, which tell which way a wide line looks.
    pub(super) fn cut_wires(&self, wires: &mut Vec<WireModel>, document: &document::Document) {
        use crate::par::prelude::*;
        let mut lines = WideLines::of(document);
        let with_looks = |wire: WireModel| {
            let wide = wire.world_width > 0.0;
            let looks = wide.then(|| lines.looks(&wire)).flatten();
            (wire, looks)
        };
        let wires_and_looks: Vec<_> = std::mem::take(wires).into_iter().map(with_looks).collect();
        *wires = wires_and_looks
            .into_par_iter()
            .flat_map_iter(|(wire, looks)| self.cut_wire(wire, looks))
            .collect();
    }

    fn cut_wire(&self, mut wire: WireModel, looks: Option<BandLooks>) -> Vec<WireModel> {
        if let Some(marker) = wire.point_marker.as_deref() {
            // The sign of a point is as large as the view says, and goes with it.
            return if self.hides_point(marker.origin) {
                Vec::new()
            } else {
                vec![wire]
            };
        }
        let drew = has_ink(&wire);
        let mut more = Vec::new();
        self.cut_text(&mut wire, &mut more);
        self.cut_fill(&mut wire);
        self.cut_lines(&mut wire, looks, &mut more);
        if !drew || has_ink(&wire) {
            more.insert(0, wire);
        }
        more
    }

    /// Items of a wire by the plane they lie in; those without an area are left out.
    fn by_plane<const N: usize>(
        &self,
        items: impl Iterator<Item = [DVec3; N]>,
    ) -> Vec<(Flat, Vec<usize>)> {
        let mut planes: Vec<(Flat, Vec<usize>)> = Vec::new();
        for (index, corners) in items.enumerate() {
            let near = self.nothing.max(longest_side(&corners) * NOTHING_BESIDE);
            let holds = |flat: &Flat| corners.iter().all(|at| flat.before(*at).abs() <= near);
            // The items of one object follow each other.
            if let Some((_, members)) = planes
                .iter_mut()
                .rev()
                .take(16)
                .find(|(flat, _)| holds(flat))
            {
                members.push(index);
            } else if let Some(flat) = Flat::through([corners[0], corners[1], corners[2]]) {
                planes.push((flat, vec![index]));
            }
        }
        planes
    }

    fn cut_fill(&self, wire: &mut WireModel) {
        if wire.fill_is_3d || wire.fill_tris.is_empty() {
            return;
        }
        let corners: Vec<DVec3> = (0..wire.fill_tris.len())
            .map(|i| fill_corner(wire, i))
            .collect();
        let corners = self.sight.before_the_eye(corners);
        let triangles: Vec<[DVec3; 3]> = corners
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| t.map(|at| self.sight.place(at)))
            .collect();
        let mut kept = vec![true; triangles.len()];
        let mut cut = Vec::new();
        for (flat, members) in self.by_plane(triangles.iter().copied()) {
            let rings: Vec<Ring> = members
                .iter()
                .map(|&i| anticlockwise(&triangles[i]))
                .collect();
            let Some(left) = self.cut(&rings, &flat, |_| false) else {
                continue;
            };
            members.iter().for_each(|&i| kept[i] = false);
            cut.extend(
                filled(&left)
                    .iter()
                    .map(|at| self.sight.point_at(flat.point_at(*at))),
            );
        }
        if kept.iter().all(|kept| *kept) {
            return;
        }
        let whole = corners
            .as_chunks::<3>()
            .0
            .iter()
            .zip(&kept)
            .filter(|(_, kept)| **kept);
        let points: Vec<DVec3> = whole
            .flat_map(|(triangle, _)| *triangle)
            .chain(cut)
            .collect();
        set_fill(wire, &points);
    }

    /// A text that shows in part becomes a wire of its own, with the outline of what
    /// shows as its clip.
    fn cut_text(&self, wire: &mut WireModel, more: &mut Vec<WireModel>) {
        if wire.text_verts.is_empty() {
            return;
        }
        let quads: Vec<[DVec3; 4]> = wire
            .text_verts
            .as_chunks::<4>()
            .0
            .iter()
            .map(|quad| {
                let corners = quad
                    .each_ref()
                    .map(|vertex| joined(vertex.pos, vertex.pos_low));
                // One that reaches past the eye has no place: it is left as it is.
                let seen = corners.iter().all(|at| self.sight.in_sight(*at));
                corners.map(|at| {
                    if seen {
                        self.sight.place(at)
                    } else {
                        DVec3::NAN
                    }
                })
            })
            .collect();
        // Which letters show at all.
        let mut shown = vec![true; quads.len()];
        let mut cuts = Vec::new();
        let quads_of = |wire: &WireModel, wanted: &[bool]| {
            let quads = wire.text_verts.as_chunks::<4>().0.iter().zip(wanted);
            quads
                .filter(|(_, wanted)| **wanted)
                .flat_map(|(quad, _)| *quad)
                .collect::<Vec<_>>()
        };
        for (flat, members) in self.by_plane(quads.iter().copied()) {
            let rings: Vec<Ring> = members.iter().map(|&i| anticlockwise(&quads[i])).collect();
            let Some((lo, hi)) = box_of_rings(&rings) else {
                continue;
            };
            // As far round the text as its pen and its halo may reach.
            let round = DVec2::splat((hi - lo).max_element());
            let pieces = self.before(&flat, (lo - round, hi + round), |_| false);
            if pieces.is_empty()
                || self
                    .that_show(area_within(&joined_areas(&rings), &pieces))
                    .is_empty()
            {
                continue;
            }
            let [x0, y0, x1, y1] = [
                lo.x - round.x,
                lo.y - round.y,
                hi.x + round.x,
                hi.y + round.y,
            ];
            let mut page = vec![vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]];
            if let Some(window) = &self.window {
                page = area_within(&page, std::slice::from_ref(window));
            }
            let shows = self.that_show(area_without(&page, &pieces));
            let mut own = vec![false; quads.len()];
            for (&i, ring) in members.iter().zip(&rings) {
                let left = self.cut(std::slice::from_ref(ring), &flat, |_| false);
                shown[i] = !shows.is_empty() && left.is_none_or(|left| !left.is_empty());
                own[i] = shown[i];
            }
            let near = self.nothing.max(round.x * NOTHING_BESIDE);
            cuts.push((flat, near, own, shows));
        }
        if cuts.is_empty() {
            return;
        }
        // What is written of it goes with the letters that show.
        let mut runs = super::pick::xclip::runs_left(wire, &shown);
        for (flat, near, own, shows) in cuts {
            let in_plane = |run: &super::model::wire_model::SearchableTextRun| {
                flat.before(self.sight.place(run.origin.into())).abs() <= near
            };
            let (written, others) = runs.into_iter().partition(in_plane);
            runs = others;
            if own.contains(&true) {
                let mut text = wire.clone();
                set_lines(&mut text, &[], None, None);
                set_fill(&mut text, &[]);
                text.text_verts = quads_of(wire, &own);
                text.text_by_layer = Vec::new();
                text.searchable_text = written;
                text.plot_clip = Some(as_one_ring(&shows).into());
                more.push(text);
                own.iter()
                    .zip(&mut shown)
                    .filter(|(own, _)| **own)
                    .for_each(|(_, left)| *left = false);
            }
        }
        wire.text_verts = quads_of(wire, &shown);
        wire.text_by_layer = Vec::new();
        wire.searchable_text = runs;
    }

    fn cut_lines(&self, wire: &mut WireModel, looks: Option<BandLooks>, more: &mut Vec<WireModel>) {
        if wire.points.len() < 2 {
            return;
        }
        let mut points: Vec<DVec3> = (0..wire.points.len())
            .map(|i| wire.point_world(i, 0.0))
            .collect();
        let past_the_eye = self.sight.eye.is_some()
            && points
                .iter()
                .any(|at| self.sight.depth(*at) > self.sight.depths[1]);
        if past_the_eye {
            // What is left has its linetype start anew, as anywhere a view cuts there.
            let deep: Vec<_> = points
                .iter()
                .map(|at| (*at, self.sight.depth(*at)))
                .collect();
            points = clip_polyline_to_depth(&deep, f64::NEG_INFINITY, self.sight.depths[1]);
            set_lines(wire, &points, None, None);
        }
        let placed: Vec<DVec3> = points.iter().map(|at| self.sight.place(*at)).collect();
        let dashed = wire.pattern_length() > 1e-6;
        if wire.world_width > 0.0 && !dashed {
            if let Some((flat, sure)) = self.band_plane(&points, &placed, looks) {
                return self.cut_band(wire, &points, &placed, &flat, sure);
            }
        }
        let Some(runs) = self.cut_line(&points, &placed) else {
            return;
        };
        let widths = (wire.taper_widths.len() == points.len()).then(|| wire.taper_widths.clone());
        // Dashes too small to be any on the page are laid out nowhere.
        let laid = dashed.then(|| self.dashes_along(wire, &placed));
        let Some(laid) = laid.filter(|laid| laid.dists.len() == points.len()) else {
            let mut left = Vec::new();
            let mut widths_left = Vec::new();
            for run in &runs {
                if !left.is_empty() {
                    left.push(DVec3::NAN);
                    widths_left.push(0.0);
                }
                left.extend(&run.points);
                if let Some(widths) = &widths {
                    widths_left.extend(run.values(widths));
                }
            }
            return set_lines(wire, &left, None, widths.map(|_| widths_left));
        };
        let scale = self.sight.scale as f32;
        let mut bare = wire.clone();
        set_fill(&mut bare, &[]);
        if !bare.text_verts.is_empty() || !bare.searchable_text.is_empty() {
            (bare.text_verts, bare.searchable_text) = (Vec::new(), Vec::new());
        }
        set_lines(wire, &[], None, None);
        for run in runs {
            let mut stations = run.values(&laid.dists);
            stations.push(laid.run_totals[run.line_start]);
            stations.iter_mut().for_each(|station| *station /= scale);
            let mut piece = bare.clone();
            let widths = widths.as_ref().map(|widths| run.values(widths));
            set_lines(&mut piece, &run.points, Some(stations), widths);
            piece.plinegen = true;
            more.push(piece);
        }
    }

    /// Where the points of a line, `placed` on the page, lie along its linetype. The
    /// pattern is laid out along the whole line, on the page: what is left of it keeps
    /// its dashes where they were.
    fn dashes_along(
        &self,
        wire: &WireModel,
        placed: &[DVec3],
    ) -> super::pipeline::wire_gpu::WireDashes {
        let mut flat = wire.clone();
        let scale = self.sight.scale as f32;
        if wire.pattern_stations.len() > placed.len() {
            flat.pattern_stations[..=placed.len()]
                .iter_mut()
                .for_each(|station| *station *= scale);
        } else {
            let middle = self.sight.middle.extend(0.0);
            let on_page: Vec<DVec3> = placed.iter().map(|at| at.with_z(0.0) - middle).collect();
            let closure = flat.dash_closure;
            set_lines(&mut flat, &on_page, None, None);
            flat.dash_closure = closure;
        }
        flat.world_width *= scale;
        flat.scale_dash_pattern(self.pattern_scale as f32);
        super::pipeline::wire_gpu::wire_distances(&flat)
    }

    /// The runs of a line that no face hides; `None` when that is all of it.
    fn cut_line(&self, points: &[DVec3], placed: &[DVec3]) -> Option<Vec<Run>> {
        let mut runs: Vec<Run> = Vec::new();
        let (mut whole, mut joined, mut line_start) = (true, false, 0);
        for i in 0..placed.len().saturating_sub(1) {
            let (a, b) = (placed[i], placed[i + 1]);
            if !a.is_finite() || !b.is_finite() {
                (joined, line_start) = (false, i + 1);
                continue;
            }
            let shown = self.shown(a, b, |cover| Some(cover.slack_for_drawn));
            whole &= shown == [[0.0, 1.0]];
            let point = |share: f64| match share {
                0.0 => points[i],
                1.0 => points[i + 1],
                _ => self.sight.between(points[i], points[i + 1], share),
            };
            joined &= shown.first().is_some_and(|first| first[0] == 0.0);
            for [from, to] in shown {
                if !joined {
                    runs.push(Run {
                        line_start,
                        ..Run::default()
                    });
                    let run = runs.last_mut()?;
                    run.points.push(point(from));
                    run.places.push((i, from));
                }
                let run = runs.last_mut()?;
                run.points.push(point(to));
                run.places
                    .push(if to == 1.0 { (i + 1, 0.0) } else { (i, to) });
                joined = to == 1.0;
            }
        }
        (!whole).then_some(runs)
    }

    /// The plane of a wide line, and whether that is certain: the one its points lie in,
    /// or, for a straight one, the one along it that looks as its object does. Seen on
    /// edge, or not known, a level one.
    fn band_plane(
        &self,
        points: &[DVec3],
        placed: &[DVec3],
        looks: Option<BandLooks>,
    ) -> Option<(Flat, bool)> {
        if let Some(flat) = Flat::of(placed) {
            return Some((flat, true));
        }
        let mut finite = points.iter().filter(|point| point.is_finite());
        let (a, b) = (*finite.next()?, *finite.next_back()?);
        let looking = |normal: DVec3| {
            let across = normal.cross(b - a).try_normalize()?;
            let c = a + across * a.distance(b);
            Flat::through([a, b, c].map(|at| self.sight.place(at)))
        };
        let own = looks.and_then(|looks| Some((looking(looks.normal)?, looks.sure)));
        let level = || looking(DVec3::Z).or_else(|| looking(self.sight.axes[2]));
        own.or_else(|| Some((level()?, false)))
    }

    /// A wide line that shows in part becomes the area of it that does. A stretch too thin
    /// to be an area on the page, as the shaft of an arrow, stays a line.
    fn cut_band(
        &self,
        wire: &mut WireModel,
        points: &[DVec3],
        placed: &[DVec3],
        flat: &Flat,
        sure: bool,
    ) {
        let Some(origin) = placed
            .iter()
            .find(|at| at.is_finite())
            .map(|at| at.truncate())
        else {
            return;
        };
        let width = |i: usize| {
            let own = wire.taper_widths.get(i).copied();
            own.unwrap_or(wire.world_width)
        };
        let scale = self.sight.scale as f32;
        let thin = |i: usize| f64::from(width(i).max(width(i + 1)) * scale) <= self.nothing;
        let on_page: Vec<[f32; 2]> = placed
            .iter()
            .map(|at| (at.truncate() - origin).as_vec2().to_array())
            .collect();
        let half = |i: usize| 0.5 * width(i) * scale;
        let rings: Vec<Ring> = crate::entities::common::wide_line_bands(&on_page, half)
            .iter()
            .filter(|(from, _)| !thin(*from))
            .map(|(_, band)| {
                let on_page = |at: &[f32; 2]| (origin + DVec2::from(at.map(f64::from))).extend(0.0);
                anticlockwise(&band.iter().map(on_page).collect::<Vec<_>>())
            })
            .collect();
        // A face the line lies on, or before, does not hide it, whichever way that is
        // turned.
        let clear_of = |cover: &Cover| {
            let mut points = placed.iter().filter(|at| at.is_finite());
            !sure && points.all(|at| cover.face.before(*at) >= -cover.slack_for_drawn)
        };
        let left = self.cut(&rings, flat, clear_of);
        // The points of the thin stretches, or of the others, by their numbers.
        let stretches = |of_the_thin: bool| {
            let mut numbers: Vec<Option<usize>> = Vec::new();
            for i in 0..placed.len().saturating_sub(1) {
                let drawn = placed[i].is_finite() && placed[i + 1].is_finite();
                if !drawn || thin(i) != of_the_thin {
                    continue;
                }
                if numbers.last() != Some(&Some(i)) {
                    let parted = (!numbers.is_empty()).then_some(None);
                    numbers.extend(parted.into_iter().chain([Some(i)]));
                }
                numbers.push(Some(i + 1));
            }
            numbers
        };
        let places = |of: &[DVec3], numbers: &[Option<usize>]| -> Vec<DVec3> {
            numbers.iter().map(|i| i.map_or(DVec3::NAN, |i| of[i])).collect()
        };
        let widths = |numbers: &[Option<usize>]| -> Vec<f32> {
            numbers.iter().map(|i| i.map_or(0.0, width)).collect()
        };
        let lines = stretches(true);
        let shown = self.cut_line(&places(points, &lines), &places(placed, &lines));
        if left.is_none() && shown.is_none() {
            return;
        }
        let own = widths(&lines);
        let mut parts = match shown {
            Some(runs) => runs.iter().map(|run| (run.points.clone(), run.values(&own))).collect(),
            None => vec![(places(points, &lines), own)],
        };
        if left.is_none() {
            let others = stretches(false);
            parts.push((places(points, &others), widths(&others)));
        }
        let mut kept = (Vec::new(), Vec::new());
        for (points, widths) in parts.into_iter().filter(|(points, _)| !points.is_empty()) {
            if !kept.0.is_empty() {
                kept.0.push(DVec3::NAN);
                kept.1.push(0.0);
            }
            kept.0.extend(points);
            kept.1.extend(widths);
        }
        if let Some(left) = left {
            let area = filled(&left);
            let area = area
                .iter()
                .map(|at| self.sight.point_at(flat.point_at(*at)));
            let fill: Vec<DVec3> = (0..wire.fill_tris.len())
                .map(|i| fill_corner(wire, i))
                .chain(area)
                .collect();
            set_fill(wire, &fill);
        }
        let widths = (!wire.taper_widths.is_empty()).then_some(kept.1);
        set_lines(wire, &kept.0, None, widths);
    }
}

fn faces_of_mesh(set: &MeshLodSet, faces: &mut Vec<Face>) {
    use document::types::Vector3;
    let Some(mesh) = set.geometry_lods().first() else {
        return;
    };
    let vertex = |i: u32| {
        let i = i as usize;
        let low = mesh.verts_low.get(i).copied().unwrap_or([0.0; 3]);
        joined(mesh.verts[i], low)
    };
    let place = |at: DVec3| {
        set.instance_transform.map_or(at, |xform| {
            let at = xform.apply(Vector3::new(at.x, at.y, at.z));
            DVec3::new(at.x, at.y, at.z)
        })
    };
    // Its normals are those of the block it is in: measured there, and as much larger as
    // the block is placed.
    let larger = set.instance_transform.map_or(1.0, |xform| {
        let axes = [Vector3::UNIT_X, Vector3::UNIT_Y, Vector3::UNIT_Z];
        axes.map(|axis| xform.apply_rotation(axis).length())
            .into_iter()
            .fold(0.0, f64::max)
    });
    let smooth = mesh.normals.len() == mesh.verts.len();
    // Only a solid has edges of its own.
    let loose = !set.has_edges();
    for face in mesh.indices.as_chunks::<3>().0 {
        let corners = face.map(vertex);
        let stray = match smooth {
            true => {
                let normals = face.map(|i| mesh.normals[i as usize]);
                larger * facet_sagitta(corners.map(|corner| corner.to_array()), normals)
            }
            false => 0.0,
        };
        faces.push(Face {
            corners: corners.map(place),
            stray,
            loose,
        });
    }
}

/// How far what is drawn on a face of a terrain may stray from it.
fn drawn_on(corners: &[DVec3; 3]) -> f64 {
    let [a, b, c] = *corners;
    let across = (b - a).cross(c - a);
    let Some(normal) = across.try_normalize() else {
        return 0.0;
    };
    // By its height and not by its length: a wall may be long and thin.
    let height = across.length() / longest_side(corners);
    let mut slope = normal.abs().to_array();
    slope.sort_by(f64::total_cmp);
    height * (DRAWN_ON + DRAWN_ON_A_SLOPE * slope[1])
}

fn longest_side(corners: &[DVec3]) -> f64 {
    let sides = corners.iter().zip(corners.iter().cycle().skip(1));
    sides.map(|(a, b)| a.distance(*b)).fold(0.0, f64::max)
}

fn joined(high: [f32; 3], low: [f32; 3]) -> DVec3 {
    DVec3::from(high.map(f64::from)) + DVec3::from(low.map(f64::from))
}

fn picture_corners(image: &ImageModel) -> [DVec3; 4] {
    std::array::from_fn(|i| joined(image.corners[i], image.corners_low[i]))
}

/// What makes a point on a triangle of a picture a corner of a smaller one, which shows
/// the same pixels there.
fn picture_corner(triangle: &[ImageQuadVertex; 3]) -> impl Fn(DVec3) -> ImageQuadVertex {
    let [a, b, c] = triangle.map(|vertex| joined(vertex.pos, vertex.pos_low));
    let [at_a, at_b, at_c] = triangle.map(|vertex| DVec2::from(vertex.uv.map(f64::from)));
    let (ab, ac) = (b - a, c - a);
    let turn = ab.cross(ac);
    let whole = turn.length_squared();
    move |at| {
        let from = at - a;
        let (to_b, to_c) = (
            from.cross(ac).dot(turn) / whole,
            ab.cross(from).dot(turn) / whole,
        );
        let uv = at_a + (at_b - at_a) * to_b + (at_c - at_a) * to_c;
        let halves = at.to_array().map(WireModel::split_ds);
        ImageQuadVertex {
            pos: halves.map(|(high, _)| high),
            uv: uv.as_vec2().to_array(),
            pos_low: halves.map(|(_, low)| low),
        }
    }
}

fn has_ink(wire: &WireModel) -> bool {
    !wire.points.is_empty()
        || !wire.fill_tris.is_empty()
        || !wire.text_verts.is_empty()
        || !wire.searchable_text.is_empty()
}

fn fill_corner(wire: &WireModel, i: usize) -> DVec3 {
    joined(
        wire.fill_tris[i],
        wire.fill_tris_low.get(i).copied().unwrap_or([0.0; 3]),
    )
}

fn halves(points: &[DVec3]) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let split = |at: &DVec3| {
        if !at.is_finite() {
            return ([f32::NAN; 3], [0.0; 3]);
        }
        let halves = at.to_array().map(WireModel::split_ds);
        (halves.map(|(high, _)| high), halves.map(|(_, low)| low))
    };
    points.iter().map(split).unzip()
}

fn set_fill(wire: &mut WireModel, corners: &[DVec3]) {
    if corners.is_empty() && wire.fill_tris.is_empty() {
        return;
    }
    (wire.fill_tris, wire.fill_tris_low) = halves(corners);
}

/// Gives a wire other lines: plain ones, no longer a circle or an arc, with where
/// each point lies along its linetype and how wide it is there.
fn set_lines(
    wire: &mut WireModel,
    points: &[DVec3],
    stations: Option<Vec<f32>>,
    widths: Option<Vec<f32>>,
) {
    let (high, low) = halves(points);
    wire.points = high.into();
    wire.points_low = low.into();
    wire.dash_closure = Default::default();
    wire.clear_tangent_geometry();
    if stations.is_some() || !wire.pattern_stations.is_empty() {
        wire.pattern_stations = stations.unwrap_or_default();
    }
    if widths.is_some() || !wire.taper_widths.is_empty() {
        wire.taper_widths = widths.unwrap_or_default();
    }
}

fn anticlockwise(ring: &[DVec3]) -> Ring {
    let mut ring: Ring = ring.iter().map(|at| at.truncate().to_array()).collect();
    if signed_area(&ring) < 0.0 {
        ring.reverse();
    }
    ring
}

/// The triangles that fill an area, three corners each.
fn filled(rings: &[Ring]) -> Vec<[f64; 2]> {
    if rings.is_empty() {
        return Vec::new();
    }
    let (points, triangles) = triangulate_rings(rings);
    let corners = triangles.into_iter().flatten().map(|i| points[i]);
    let corners: Vec<[f64; 2]> = corners.collect();
    // All wound the same way, as whoever joins them again expects.
    let turned = |triangle: &[[f64; 2]; 3]| {
        let [a, b, c] = *triangle;
        if signed_area(triangle) < 0.0 {
            [a, c, b]
        } else {
            [a, b, c]
        }
    };
    corners.as_chunks::<3>().0.iter().flat_map(turned).collect()
}
