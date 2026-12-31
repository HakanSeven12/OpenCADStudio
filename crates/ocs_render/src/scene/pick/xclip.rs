//! XCLIP clip-boundary application for block references.
//!
//! A block reference (INSERT) may carry an `AcDbSpatialFilter` under its
//! extension dictionary (`ACAD_FILTER` → `SPATIAL`). When present and enabled,
//! only the portion of the block's geometry inside the boundary polygon is
//! drawn. This module resolves the filter, builds the world-space boundary
//! polygon, and clips the expanded block [`WireModel`]s to it.
//!
//! The boundary is drawn on a plane and cuts straight through it, however far a
//! thing lies before or behind. On a plan that is 2D (XY), after the INSERT
//! transform has been applied, matching the space the block wires are already
//! emitted in; the boundary of a block that stands upright or on a slope turns
//! with it, and cuts along its own direction ([`Clip`]). A front and a back plane,
//! parallel to the boundary, may bound what shows along that direction (Clipdepth).

use document::entities::Insert;
use document::objects::{ObjectType, SpatialFilter};
use document::types::{Handle, Transform, Vector3};
use document::Document;
use glam::DVec3;
use ocs_geom::geom2d::{contains, Curve, Line, Tolerance};

use crate::entities::transform::WorkingPlane;
use crate::scene::model::wire_model::{
    decode_pattern_station_map, encode_pattern_stations, pattern_station_values,
    SearchableTextRun, WireModel,
};

mod wide_lines;

use wide_lines::{areas_cut_aslant, reach, without};

const NAN3: [f32; 3] = [f32::NAN, f32::NAN, f32::NAN];

/// A boundary that leans from straight down by less than this (the sine of the
/// angle) looks straight down.
const LOOKS_DOWN: f64 = 1e-6;

/// A flat side of what a clip shows.
#[derive(Clone, Copy, Debug)]
pub(in crate::scene) struct Wall {
    /// Its normal, towards what shows, and how far along it the wall lies.
    inward: DVec3,
    from: f64,
    /// How far from it rounding may have put what was drawn on it.
    near: f64,
    /// Whether things end there, and not only a part that another one goes on.
    pub ends: bool,
}

impl Wall {
    fn through(at: DVec3, inward: DVec3) -> Self {
        let near = 1e-9 + Self::rounding(at);
        Self { inward, from: at.dot(inward), near, ends: true }
    }

    /// How exact a place is, by how far from the origin it lies.
    fn rounding(at: DVec3) -> f64 {
        1e-13 * at.abs().element_sum()
    }

    fn slack(&self, at: DVec3) -> f64 {
        self.near + Self::rounding(at)
    }

    /// How far inside it a point lies; what lies on it is inside, by as much as rounding
    /// takes.
    pub fn depth(&self, at: DVec3) -> f64 {
        at.dot(self.inward) - self.from + self.slack(at)
    }

    /// Whether a line from `a` to `b` runs along it.
    pub fn carries(&self, a: DVec3, b: DVec3) -> bool {
        let on = |at: &DVec3| (at.dot(self.inward) - self.from).abs() <= self.slack(*at);
        [a, b].iter().all(on)
    }

    /// What tells it from any other: its normal, and how far along it the wall lies.
    pub fn place(&self) -> (DVec3, f64) {
        (self.inward, self.from)
    }

    /// What is left inside it of a share of the way from `a` to `b`.
    pub fn share_inside(&self, a: DVec3, b: DVec3, [from, to]: [f64; 2]) -> Option<[f64; 2]> {
        let (start, end) = (self.depth(a), self.depth(b));
        let share = match (start >= 0.0, end >= 0.0) {
            (true, true) => return Some([from, to]),
            (false, false) => return None,
            (true, false) => [from, to.min(start / (start - end))],
            (false, true) => [from.max(start / (start - end)), to],
        };
        // What no more than touches it leaves nothing.
        ((share[1] - share[0]) * a.distance(b) > 4.0 * self.slack(a)).then_some(share)
    }

    pub fn transformed(&self, xform: &Transform) -> Self {
        let turned = |v: DVec3| {
            let v = xform.apply_rotation(Vector3::new(v.x, v.y, v.z));
            DVec3::new(v.x, v.y, v.z)
        };
        let at = self.inward * self.from;
        let at = xform.apply(Vector3::new(at.x, at.y, at.z));
        // A plane goes as two lines in it do, however the block is stretched.
        let (across, up) = self.inward.any_orthonormal_pair();
        let normal = turned(across).cross(turned(up)).normalize_or_zero();
        let before = turned(self.inward);
        let inward = if normal.dot(before) < 0.0 { -normal } else { normal };
        let moved = Self::through(DVec3::new(at.x, at.y, at.z), inward);
        Self { near: moved.near.max(self.near * before.length()), ends: self.ends, ..moved }
    }
}

/// What the boundary of a clipped block lets show: all that lies within its outline,
/// seen the way the boundary looks, near or far unless it has a depth.
#[derive(Clone, Debug)]
pub struct Clip {
    /// The outline in space, and the way the boundary looks.
    ring: Vec<DVec3>,
    axis: DVec3,
    /// Right, up and towards who looks at a boundary that does not look straight
    /// down.
    turn: Option<[DVec3; 3]>,
    /// The outline along the first two of `turn`, or in x and y without it.
    outline: Vec<[f64; 2]>,
    /// Where a slit joins two rings of the outline, as those of an inverted clip: around the
    /// block and around the part cut out of it. It goes out from the first of these corners
    /// and comes back to the second.
    slit: Option<(usize, usize)>,
    /// The outline without it, as closed rings with a non-finite point after each.
    rings: Option<Vec<[f64; 2]>>,
    /// Its front and its back plane, if it has them.
    depth: Vec<Wall>,
    /// Whether a line that runs along a side of the outline shows: it does on a
    /// rectangle, and not on any other outline.
    sides_show: bool,
    /// Whether the clip is inverted: it hides what its outline goes around, and shows all
    /// else, also what lies past the box around the block that the outline was kept with.
    inverted: bool,
}

impl Clip {
    fn new(ring: Vec<DVec3>, axis: DVec3) -> Self {
        let clip = Self::bare(ring, axis);
        let slit = slit_of(&clip.outline);
        clip.split(slit)
    }

    fn bare(ring: Vec<DVec3>, axis: DVec3) -> Self {
        let towards = axis.normalize_or(DVec3::Z);
        let leans = towards.truncate().length() > LOOKS_DOWN;
        let turn = leans.then(|| {
            // Right is level, as on the face of a wall.
            let right = DVec3::Z.cross(towards).normalize();
            [right, towards.cross(right), towards]
        });
        let mut clip = Self {
            ring,
            axis,
            turn,
            outline: Vec::new(),
            slit: None,
            rings: None,
            depth: Vec::new(),
            sides_show: true,
            inverted: false,
        };
        clip.outline = clip.ring.iter().map(|at| clip.place(*at).truncate().to_array()).collect();
        clip
    }

    fn split(mut self, slit: Option<(usize, usize)>) -> Self {
        self.slit = slit;
        self.rings = slit.map(|slit| {
            let closed = |ring: Vec<[f64; 2]>| {
                let first = ring[0];
                ring.into_iter().chain([first, [f64::NAN; 2]])
            };
            without_slit(&self.outline, slit).into_iter().flat_map(closed).collect()
        });
        self
    }

    /// A boundary drawn on the plan.
    pub fn on_plan(outline: &[[f64; 2]]) -> Self {
        Self::new(outline.iter().map(|&[x, y]| DVec3::new(x, y, 0.0)).collect(), DVec3::Z)
    }

    /// The clip of a block reference that `xform` places, when it has one that is on.
    pub fn of_reference(doc: &Document, insert: &Insert, xform: &Transform) -> Option<Self> {
        let filter = insert_spatial_filter(doc, insert)?;
        let mut clip = Self::of(filter, xform);
        // Only an outline with a slit can be one, and to look for the record is dear.
        clip.inverted = clip.rings.is_some() && doc.inverted_clip(filter.handle).is_some();
        Some(clip)
    }

    /// The same for something at `points` of the drawing: the outline of an inverted clip
    /// goes around that too.
    pub(in crate::scene) fn holding(
        &self,
        points: impl IntoIterator<Item = DVec3>,
    ) -> std::borrow::Cow<'_, Self> {
        use std::borrow::Cow;
        if !self.inverted {
            return Cow::Borrowed(self);
        }
        let none = (glam::DVec2::INFINITY, glam::DVec2::NEG_INFINITY);
        let (lo, hi) = points
            .into_iter()
            .map(|at| self.place(at).truncate())
            .filter(|at| at.is_finite())
            .fold(none, |(lo, hi), at| (lo.min(at), hi.max(at)));
        let rings = rings_of(self.sides());
        let wide = |ring: &&Vec<[f64; 2]>| {
            let xs = || ring.iter().map(|at| at[0]);
            xs().fold(f64::MIN, f64::max) - xs().fold(f64::MAX, f64::min)
        };
        let by_width = |a: &&Vec<[f64; 2]>, b: &&Vec<[f64; 2]>| wide(a).total_cmp(&wide(b));
        let (Some(hole), Some(around)) =
            (rings.iter().min_by(by_width), rings.iter().max_by(by_width))
        else {
            return Cow::Borrowed(self);
        };
        if lo.x > hi.x || box_lies_inside(lo.to_array(), hi.to_array(), around) {
            return Cow::Borrowed(self);
        }
        let corners = hole.iter().map(|at| glam::DVec2::from(*at));
        let (lo, hi) = corners.fold((lo, hi), |(lo, hi), at| (lo.min(at), hi.max(at)));
        let near = self.place(self.ring[0]).z;
        let outline = inverted_ring(hole, (lo.to_array(), hi.to_array()));
        let ring = outline.iter().map(|at| self.point_at(DVec3::new(at[0], at[1], near)));
        // It ends with the seven corners around the block.
        let slit = (outline.len() - 8, outline.len() - 1);
        Cow::Owned(Self {
            depth: self.depth.clone(),
            sides_show: self.sides_show,
            inverted: true,
            ..Self::bare(ring.collect(), self.axis).split(Some(slit))
        })
    }

    /// The boundary `filter` keeps for the block that `xform` places.
    ///
    /// Boundary points are stored in the clip boundary's coordinate system. The
    /// clip boundary transform maps block-reference points into that system, so
    /// its inverse brings the vertices back; the `inverse_block_transform` maps
    /// them into the block's coordinate system, then the INSERT transform maps
    /// that to world — `world = T_insert · M⁻¹ · B⁻¹ · vert`. Clips made on the plan,
    /// here or by the reference product, store `B` as the identity; those made on
    /// another plane keep that plane there, and other writers the insert's rotation.
    /// (For a clip made against the current insert, `M⁻¹` is the insert's own
    /// inverse and the two transforms cancel, leaving the vertices in WCS; when the
    /// insert was later rescaled the stored `M⁻¹` still places the clip correctly.)
    /// Two points describe a rectangle (opposite corners); three or more an
    /// explicit polygon. The filter's `inverse_block_transform` is used as stored:
    /// the codec decodes the on-disk column-major 4x3 layout into row-major
    /// `Matrix4`.
    ///
    /// The front and the back plane lie at their distances along the z of the clip
    /// boundary's coordinate system: what is over the one or under the other does not
    /// show. A back plane that is not behind the front one is not applied.
    pub fn of(filter: &SpatialFilter, xform: &Transform) -> Self {
        let from_boundary = from_boundary(filter);
        let place = |x: f64, y: f64, z: f64| {
            let reference = from_boundary.apply(Vector3::new(x, y, z));
            let at = xform.apply(filter.inverse_block_transform.transform_point(reference));
            DVec3::new(at.x, at.y, at.z)
        };
        let points: Vec<[f64; 2]> = match &filter.boundary_points[..] {
            [a, b] => vec![[a.x, a.y], [b.x, a.y], [b.x, b.y], [a.x, b.y]],
            points => points.iter().map(|p| [p.x, p.y]).collect(),
        };
        // As it is kept: a block stretched one way since would pull the slit open.
        let slit = slit_of(&points);
        let ring = points.into_iter().map(|[x, y]| place(x, y, 0.0)).collect();
        let axis = place(0.0, 0.0, 1.0) - place(0.0, 0.0, 0.0);
        let mut clip = Self::bare(ring, axis).split(slit);
        clip.sides_show = filter.boundary_points.len() == 2;
        let to_drawing = from_boundary
            .then(&Transform::from_matrix(filter.inverse_block_transform))
            .then(xform);
        let front = filter.front_clip;
        let back = filter.back_clip.filter(|back| front.is_none_or(|front| *back < front));
        let wall = |at: f64, inward: DVec3| {
            Wall::through(DVec3::Z * at, inward).transformed(&to_drawing)
        };
        clip.depth.extend(front.map(|at| wall(at, DVec3::NEG_Z)));
        clip.depth.extend(back.map(|at| wall(at, DVec3::Z)));
        clip
    }

    /// The outline in x and y, when that is all there is to it: the boundary looks
    /// straight down and has no depth.
    pub fn plan_outline(&self) -> Option<&[[f64; 2]]> {
        (self.turn.is_none() && self.depth.is_empty()).then_some(self.outline.as_slice())
    }

    /// What tells it from any other, as numbers measured from `origin`: from above, when
    /// it looks straight down and has no depth.
    pub(in crate::scene) fn shape_from(&self, origin: DVec3) -> Vec<f64> {
        let sides = f64::from(u8::from(self.sides_show) + 2 * u8::from(self.inverted));
        if let Some(outline) = self.plan_outline() {
            let points = outline.iter().flat_map(|at| [at[0] - origin.x, at[1] - origin.y]);
            return points.chain([sides]).collect();
        }
        let ring = self.ring.iter().map(|at| *at - origin);
        let depth = self.depth.iter().flat_map(|wall| {
            [wall.inward, DVec3::splat(wall.from - origin.dot(wall.inward))]
        });
        let points = ring.chain(self.turn.into_iter().flatten()).chain(depth);
        points.flat_map(|at| at.to_array()).chain([sides]).collect()
    }

    /// The outline in space.
    pub fn ring(&self) -> &[DVec3] {
        &self.ring
    }

    /// The outline as a closed polyline in the plane it was drawn on.
    pub fn polyline(&self) -> document::entities::LwPolyline {
        let plane = WorkingPlane::of_normal(if self.turn.is_some() { self.axis } else { DVec3::Z });
        let points: Vec<DVec3> = self.ring.iter().map(|at| plane.to_local(*at)).collect();
        let vertex = |at: &DVec3| document::types::Vector2::new(at.x, at.y);
        let mut polyline =
            document::entities::LwPolyline::from_points(points.iter().map(vertex).collect());
        polyline.is_closed = true;
        polyline.normal = Vector3::new(plane.z.x, plane.z.y, plane.z.z);
        polyline.elevation = points.first().map_or(0.0, |at| at.z);
        polyline
    }

    /// Where it cuts a plane, in the coordinates of that; `None` when it runs along it, and
    /// when nothing of the plane shows.
    pub(in crate::scene) fn outline_on(&self, plane: &WorkingPlane) -> Option<Vec<[f64; 2]>> {
        let along = plane.vector_to_local(self.axis);
        if along.z.abs() <= LOOKS_DOWN * along.length() {
            return None;
        }
        let on_plane = |at: &DVec3| {
            let at = plane.to_local(*at);
            at - along * (at.z / along.z)
        };
        let mut outline: Vec<DVec3> = self.ring.iter().map(on_plane).collect();
        for wall in &self.depth {
            let depth = |at: &DVec3| wall.depth(plane.to_world(*at));
            outline = keep_within(&outline, depth, |a, b, t| a.lerp(*b, t));
        }
        let points = outline.iter().map(|at| at.truncate().to_array());
        (outline.len() >= 3).then(|| points.collect())
    }

    /// Its outline as it sees it: its points lie among those of [`Self::place`].
    pub(in crate::scene) fn outline(&self) -> &[[f64; 2]] {
        &self.outline
    }

    /// The sides of its outline, for what asks on which side of them something lies.
    fn sides(&self) -> &[[f64; 2]] {
        self.rings.as_deref().unwrap_or(&self.outline)
    }

    /// Whether the box around `points`, as it sees them, lies inside its outline, clear
    /// of the edges, and within its depth.
    pub(in crate::scene) fn holds(&self, points: impl IntoIterator<Item = DVec3>) -> bool {
        let none = (glam::DVec2::INFINITY, glam::DVec2::NEG_INFINITY);
        let mut within = true;
        let (lo, hi) = points
            .into_iter()
            .inspect(|at| within &= self.reaches(*at))
            .map(|at| self.place(at).truncate())
            .fold(none, |(lo, hi), at| (lo.min(at), hi.max(at)));
        within && lo.x <= hi.x && box_lies_inside(lo.to_array(), hi.to_array(), self.sides())
    }

    /// Whether the box around `points`, as it sees them, lies outside its outline or past
    /// its depth. It may still not show where the outline goes in.
    pub(in crate::scene) fn misses(&self, points: &[DVec3]) -> bool {
        let past = |wall: &Wall| points.iter().all(|at| wall.depth(*at) < 0.0);
        if self.depth.iter().any(past) {
            return true;
        }
        let around = |points: &mut dyn Iterator<Item = glam::DVec2>| {
            let none = (glam::DVec2::INFINITY, glam::DVec2::NEG_INFINITY);
            points.fold(none, |(lo, hi), at| (lo.min(at), hi.max(at)))
        };
        let (lo, hi) = around(&mut points.iter().map(|at| self.place(*at).truncate()));
        let (from, to) = around(&mut self.outline.iter().map(|at| glam::DVec2::from(*at)));
        let near = 1e-9 + points.iter().map(|at| Wall::rounding(*at)).fold(0.0, f64::max);
        lo.cmpgt(to + near).any() || hi.cmplt(from - near).any()
    }

    /// Whether a point lies within its depth.
    fn reaches(&self, at: DVec3) -> bool {
        self.depth.iter().all(|wall| wall.depth(at) >= 0.0)
    }

    /// Its front and its back plane.
    pub(in crate::scene) fn depth(&self) -> &[Wall] {
        &self.depth
    }

    /// The stretches of the way from `a` to `b` that show, as shares of it. `p0` and `p1`
    /// are the two as `outline` has them, which is its own in single precision.
    fn stretches(
        &self,
        [a, b]: [DVec3; 2],
        [p0, p1]: [[f32; 3]; 2],
        outline: &[[f32; 2]],
    ) -> Vec<(f32, f32)> {
        let all = Some([0.0, 1.0]);
        let within = |share: Option<_>, wall: &Wall| wall.share_inside(a, b, share?);
        let Some([from, to]) = self.depth.iter().fold(all, within) else {
            return Vec::new();
        };
        let mut shown = shown_stretches(p0, p1, outline, self.sides_show);
        if (from, to) != (0.0, 1.0) {
            let (from, to) = (from as f32, to as f32);
            shown.iter_mut().for_each(|part| *part = (part.0.max(from), part.1.min(to)));
            shown.retain(|(start, end)| start < end);
        }
        shown
    }

    /// The parts of flat triangles within its depth, as triangles.
    fn triangles_within(&self, mut triangles: Vec<DVec3>) -> Vec<DVec3> {
        for wall in &self.depth {
            let mut left = Vec::with_capacity(triangles.len());
            for triangle in triangles.as_chunks::<3>().0 {
                let part = keep_within(triangle, |at| wall.depth(*at), |a, b, t| a.lerp(*b, t));
                left.extend((2..part.len()).flat_map(|k| [part[0], part[k - 1], part[k]]));
            }
            triangles = left;
        }
        triangles
    }

    /// The rings of its outline from the first point of it, and that point.
    fn rings(&self) -> (Vec<Vec<[f64; 2]>>, glam::DVec2) {
        let first = self.outline.first().copied().map_or(glam::DVec2::ZERO, glam::DVec2::from);
        let from_first = |at: &[f64; 2]| (glam::DVec2::from(*at) - first).to_array();
        (rings_of(&self.sides().iter().map(from_first).collect::<Vec<_>>()), first)
    }

    /// The wall through a side of its outline, given from `first`, whose inside lies on the
    /// left of the way from `a` to `b`, or on the right when `left` is negative.
    fn wall(&self, first: glam::DVec2, [a, b]: [glam::DVec2; 2], left: f64) -> Wall {
        let inward = (b - a).perp().normalize_or_zero() * left.signum();
        let at = self.point_at((a + first).extend(0.0));
        Wall::through(at, self.point_at(inward.extend(0.0)))
    }

    /// What it shows as convex parts, each within all of its walls.
    pub(in crate::scene) fn parts(&self) -> Vec<Vec<Wall>> {
        use glam::DVec2;
        let (rings, first) = self.rings();
        let sides = sides_of(&rings);
        // Whether the middle of a side of a part lies on a side it runs along.
        let ends = |[a, b]: [DVec2; 2]| {
            let (middle, way) = ((a + b) * 0.5, (b - a).normalize_or_zero());
            sides.iter().any(|[from, to]| {
                let side = (*to - *from).normalize_or_zero();
                let off = middle - *from;
                way.perp_dot(side).abs() < 1e-6
                    && side.perp_dot(off).abs() <= 1e-6 * from.length().max(to.length())
                    && (0.0..=from.distance(*to)).contains(&side.dot(off))
            })
        };
        let part = |corners: Vec<[f64; 2]>| -> Vec<Wall> {
            let sides = sides_of(&[corners]);
            let area: f64 = sides.iter().map(|[a, b]| a.perp_dot(*b)).sum();
            let wall = |side: &[DVec2; 2]| Wall { ends: ends(*side), ..self.wall(first, *side, area) };
            let long = sides.iter().filter(|[a, b]| a.distance(*b) > 1e-12 * (a.length() + b.length()));
            long.map(wall).chain(self.depth.iter().copied()).collect()
        };
        convex_parts(rings).into_iter().map(part).collect()
    }

    /// The sides of its outline along which a line does not show, each as the wall through
    /// it and those where it begins and ends. A rectangle has none.
    pub(in crate::scene) fn hidden_sides(&self) -> Vec<[Wall; 3]> {
        if self.sides_show {
            return Vec::new();
        }
        let (rings, first) = self.rings();
        let walls = |[a, b]: &[glam::DVec2; 2]| {
            let across = (*b - *a).perp();
            let begins = self.wall(first, [*a, *a - across], 1.0);
            let ends = self.wall(first, [*b, *b + across], 1.0);
            [self.wall(first, [*a, *b], 1.0), begins, ends]
        };
        sides_of(&rings).iter().filter(|[a, b]| a != b).map(walls).collect()
    }

    /// Whether it has an area to show anything in.
    pub fn is_area(&self) -> bool {
        self.outline.len() >= 3
    }

    /// The boundary of a block in a block that `xform` places.
    pub fn transformed(&self, xform: &Transform) -> Self {
        let placed = |at: DVec3| {
            let at = xform.apply(Vector3::new(at.x, at.y, at.z));
            DVec3::new(at.x, at.y, at.z)
        };
        let axis = xform.apply_rotation(Vector3::new(self.axis.x, self.axis.y, self.axis.z));
        let ring = self.ring.iter().map(|at| placed(*at)).collect();
        Self {
            depth: self.depth.iter().map(|wall| wall.transformed(xform)).collect(),
            sides_show: self.sides_show,
            inverted: self.inverted,
            ..Self::bare(ring, DVec3::new(axis.x, axis.y, axis.z)).split(self.slit)
        }
    }

    /// The same boundary, `by` further.
    pub fn moved(&self, by: DVec3) -> Self {
        let further = |wall: &Wall| Wall {
            from: wall.from + by.dot(wall.inward),
            near: wall.near + Wall::rounding(by),
            ..*wall
        };
        Self {
            depth: self.depth.iter().map(further).collect(),
            sides_show: self.sides_show,
            inverted: self.inverted,
            ..Self::bare(self.ring.iter().map(|at| *at + by).collect(), self.axis).split(self.slit)
        }
    }

    /// A point of the drawing as the boundary sees it: right, up and how near.
    pub(in crate::scene) fn place(&self, at: DVec3) -> DVec3 {
        self.turn.map_or(at, |turn| DVec3::from(turn.map(|axis| at.dot(axis))))
    }

    /// The point of the drawing that [`Self::place`] puts there.
    fn point_at(&self, placed: DVec3) -> DVec3 {
        self.turn.map_or(placed, |[right, up, towards]| {
            right * placed.x + up * placed.y + towards * placed.z
        })
    }

    /// The point the geometry is measured from while it is cut, as the boundary sees
    /// it: single precision reaches that far.
    fn origin(&self) -> DVec3 {
        let first = self.place(self.ring[0]);
        if self.turn.is_some() { first } else { first.with_z(0.0) }
    }

    /// Its [`Self::sides`] measured from `origin`.
    fn sides_from(&self, origin: DVec3) -> Vec<[f32; 2]> {
        let from = |&[x, y]: &[f64; 2]| [(x - origin.x) as f32, (y - origin.y) as f32];
        self.sides().iter().map(from).collect()
    }

    /// The parts of closed rings of the drawing that show, each in the plane its ring
    /// lies in.
    fn cut_rings(&self, rings: impl IntoIterator<Item = Vec<DVec3>>) -> Vec<Vec<DVec3>> {
        let origin = self.origin();
        let pieces = convex_pieces(&self.sides_from(origin));
        let mut left = Vec::new();
        for mut ring in rings {
            for wall in &self.depth {
                ring = keep_within(&ring, |at| wall.depth(*at), |a, b, t| a.lerp(*b, t));
            }
            let ring: Vec<[f32; 3]> =
                ring.iter().map(|at| (self.place(*at) - origin).as_vec3().to_array()).collect();
            for piece in &pieces {
                let part = sutherland_hodgman(&ring, piece);
                if part.len() >= 3 {
                    let point = |at: &[f32; 3]| self.point_at(glam::Vec3::from(*at).as_dvec3() + origin);
                    left.push(part.iter().map(point).collect());
                }
            }
        }
        left
    }

    /// Cuts the outline of a fill, which is given in the plane it lies in; NaN
    /// separates its rings.
    pub(in crate::scene) fn cut_in_plane(
        &self,
        plane: &crate::scene::model::hatch_model::FillPlane,
        outline: &[[f32; 2]],
    ) -> Vec<[f32; 2]> {
        let plane = ocs_geom::space::Plane::from_axes(plane.origin, plane.x_axis, plane.y_axis);
        let rings = outline.split(|at| !at[0].is_finite() || !at[1].is_finite()).map(|ring| {
            ring.iter().map(|at| DVec3::from(plane.point_at(at.map(f64::from)))).collect()
        });
        let rings: Vec<Vec<DVec3>> = rings.collect();
        let clip = self.holding(rings.iter().flatten().copied());
        let mut left: Vec<[f32; 2]> = Vec::new();
        for ring in clip.cut_rings(rings) {
            let ring: Option<Vec<_>> = ring.iter().map(|at| plane.project(at.to_array())).collect();
            let Some(ring) = ring else {
                continue;
            };
            if !left.is_empty() {
                left.push([f32::NAN; 2]);
            }
            left.extend(ring.into_iter().map(|at| at.map(|v| v as f32)));
        }
        left
    }

    /// Cuts a hatch in the plane it lies in; `false` when nothing of it shows.
    pub(in crate::scene) fn cut_hatch(
        &self,
        hatch: &mut crate::scene::model::hatch_model::HatchModel,
    ) -> bool {
        let [x, y] = hatch.world_origin;
        // One without a plane lies on the ground.
        let ground = crate::scene::model::hatch_model::FillPlane {
            origin: [x, y, 0.0],
            x_axis: [1.0, 0.0, 0.0],
            y_axis: [0.0, 1.0, 0.0],
        };
        let (plane, outline) = match (hatch.fill_plane, &hatch.fill_plane_boundary) {
            (Some(plane), Some(outline)) => (plane, std::sync::Arc::clone(outline)),
            _ => (ground, std::sync::Arc::clone(&hatch.boundary)),
        };
        let left = self.cut_in_plane(&plane, &outline);
        let above = outline_from_above(&plane, [x, y], &left);
        hatch.boundary_wcs = None;
        if hatch.fill_plane.is_some() {
            hatch.set_cut_outline(above, left);
        } else {
            hatch.boundary = std::sync::Arc::new(above);
        }
        !hatch.boundary.is_empty()
    }

    /// Clips every wire in `wires`. Polylines are split into NaN-separated inside
    /// runs; fill triangles are clipped against the polygon; snap / key vertices
    /// outside the boundary are dropped. Wires left with no geometry are removed.
    pub fn clip_wires(&self, wires: &mut Vec<WireModel>) {
        if self.is_area() {
            clip_all(wires, self);
        }
    }
}

/// The outline of a fill given in its plane, seen from above: from `origin`.
pub(in crate::scene) fn outline_from_above(
    plane: &crate::scene::model::hatch_model::FillPlane,
    origin: [f64; 2],
    outline: &[[f32; 2]],
) -> Vec<[f32; 2]> {
    let plane = ocs_geom::space::Plane::from_axes(plane.origin, plane.x_axis, plane.y_axis);
    let above = |at: &[f32; 2]| {
        let [x, y, _] = plane.point_at(at.map(f64::from));
        [(x - origin[0]) as f32, (y - origin[1]) as f32]
    };
    outline.iter().map(above).collect()
}

/// Resolve the extension dictionary handle for an object or entity, checking the entity's
/// field, document lookup tables, and owned Dictionary / DictionaryWithDefault objects.
fn resolve_extension_dictionary(doc: &Document, owner: Handle) -> Option<Handle> {
    if let Some(entity) = doc.get_entity(owner) {
        if let Some(h) = entity.common().xdictionary_handle {
            if !h.is_null() {
                return Some(h);
            }
        }
    }
    if let Some(h) = doc.extension_dictionary_handle(owner) {
        if !h.is_null() {
            return Some(h);
        }
    }
    doc.objects
        .iter()
        .find_map(|(handle, object)| match object {
            ObjectType::Dictionary(d) if d.owner == owner && !handle.is_null() => Some(*handle),
            ObjectType::DictionaryWithDefault(d) if d.owner == owner && !handle.is_null() => {
                Some(*handle)
            }
            _ => None,
        })
}

/// The INSERT's extension dictionary through its own link, or the stored
/// INSERT's when `ins` is a copy taken before the link was made. Render walks
/// ask this for every INSERT, so it must not fall back to a scan of every
/// object: [`Document::extension_dictionary_handle`] scans for an entity
/// without a linked dictionary. Readers and `ensure_extension_dictionary`
/// set the link.
fn linked_extension_dictionary(doc: &Document, ins: &Insert) -> Option<Handle> {
    ins.common
        .xdictionary_handle
        .or_else(|| {
            doc.get_entity(ins.common.handle)
                .and_then(|stored| stored.common().xdictionary_handle)
        })
        .filter(|h| !h.is_null())
}

/// Resolve the enabled XCLIP spatial filter for `ins`, if any.
///
/// Walks the INSERT's extension dictionary: `xdictionary → ACAD_FILTER
/// (dictionary) → SPATIAL (SpatialFilter)`. Returns `None` when there is no
/// filter, it is disabled (code 71 = 0), or it has fewer than two boundary
/// points.
pub fn insert_spatial_filter<'a>(doc: &'a Document, ins: &Insert) -> Option<&'a SpatialFilter> {
    let xdict = linked_extension_dictionary(doc, ins)?;
    let acad_filter = dict_entry(doc, xdict, "ACAD_FILTER")?;
    let spatial = dict_entry(doc, acad_filter, "SPATIAL")?;
    match doc.objects.get(&spatial)? {
        ObjectType::SpatialFilter(sf) if sf.display_enabled && sf.boundary_points.len() >= 2 => {
            Some(sf)
        }
        _ => None,
    }
}

// ── Editing (XCLIP) ─────────────────────────────────────────────────────────

/// The filter's handle, when the insert has one (enabled or not).
pub fn filter_handle(doc: &Document, insert: Handle) -> Option<Handle> {
    let Some(document::EntityType::Insert(ins)) = doc.get_entity(insert) else {
        return None;
    };
    let xdict = linked_extension_dictionary(doc, ins)?;
    let acad_filter = dict_entry(doc, xdict, "ACAD_FILTER")?;
    let spatial = dict_entry(doc, acad_filter, "SPATIAL")?;
    matches!(
        doc.objects.get(&spatial),
        Some(ObjectType::SpatialFilter(_))
    )
    .then_some(spatial)
}

const ROUNDTRIP: &str = "ACAD_XREC_ROUNDTRIP";
const INVERTED: &str = "ACAD_INVERTEDCLIP_ROUNDTRIP";
const INVERTED_COMPARE: &str = "ACAD_INVERTEDCLIP_ROUNDTRIP_COMPARE";

/// The boundary an inverted clip was drawn with (WCS), kept beside the
/// filter's ring in an ACAD_XREC_ROUNDTRIP record as the reference keeps it.
pub fn inverted_boundary(doc: &Document, filter: &SpatialFilter) -> Option<Vec<[f64; 2]>> {
    let x = doc.xrecord(filter.handle, ROUNDTRIP)?;
    let mut points = Vec::new();
    let mut inside = false;
    for entry in &x.entries {
        match &entry.value {
            document::objects::XRecordValue::String(s) if entry.code == 102 => {
                inside = s == INVERTED;
            }
            document::objects::XRecordValue::Point3D(px, py, _) if inside && entry.code == 10 => {
                points.push([*px, *py]);
            }
            _ => {}
        }
    }
    (points.len() >= 2).then_some(points)
}

/// The inverted boundary drawn as the XCLIP frame and generated polyline,
/// else the stored one; rectangles as four corners (WCS through the stored
/// transforms).
pub fn clip_outline_world(doc: &Document, filter: &SpatialFilter, xform: &Transform) -> Clip {
    let clip = Clip::of(filter, xform);
    // Only an outline with a slit can be one, and to look for the record is dear.
    match clip.rings.as_ref().and_then(|_| inverted_boundary(doc, filter)) {
        Some(points) => {
            let mut outline = filter.clone();
            outline.boundary_points = points
                .iter()
                .map(|p| document::types::Vector2::new(p[0], p[1]))
                .collect();
            Clip::of(&outline, xform)
        }
        None => clip,
    }
}

pub use crate::entities::inverted_clip::{inverted_ring, rectangle_corners};

/// Remove an insert's clip (the filter and what it owns).
pub fn remove_insert_clip(doc: &mut Document, insert: Handle) -> bool {
    let Some(spatial) = filter_handle(doc, insert) else {
        return false;
    };
    if let Some(xdict) = doc.extension_dictionary_handle(spatial) {
        let children: Vec<Handle> = match doc.objects.get(&xdict) {
            Some(ObjectType::Dictionary(d)) => d.entries.iter().map(|(_, h)| *h).collect(),
            Some(ObjectType::DictionaryWithDefault(d)) => {
                d.entries.iter().map(|(_, h)| *h).collect()
            }
            _ => Vec::new(),
        };
        for child in children {
            doc.objects.remove(&child);
        }
        doc.objects.remove(&xdict);
    }
    doc.objects.remove(&spatial);
    for object in doc.objects.values_mut() {
        match object {
            ObjectType::Dictionary(d) => d.entries.retain(|(_, h)| *h != spatial),
            ObjectType::DictionaryWithDefault(d) => d.entries.retain(|(_, h)| *h != spatial),
            _ => {}
        }
    }
    true
}

/// Turn an insert's clip display on or off; false when it has none.
pub fn set_insert_clip_enabled(doc: &mut Document, insert: Handle, on: bool) -> bool {
    let Some(spatial) = filter_handle(doc, insert) else {
        return false;
    };
    if let Some(ObjectType::SpatialFilter(f)) = doc.objects.get_mut(&spatial) {
        f.display_enabled = on;
    }
    true
}

/// What takes the coordinates of a filter's boundary to those its block was placed in.
fn from_boundary(filter: &SpatialFilter) -> Transform {
    crate::scene::inverse_affine(&Transform::from_matrix(filter.clip_bound_transform))
        .unwrap_or_else(Transform::identity)
}

/// How far before the boundary of an insert's clip a point of the drawing lies: the
/// distance a front or a back plane through it is kept at.
pub fn depth_at(doc: &Document, insert: Handle, at: DVec3) -> Option<f64> {
    let Some(document::EntityType::Insert(ins)) = doc.get_entity(insert) else {
        return None;
    };
    let Some(ObjectType::SpatialFilter(filter)) = doc.objects.get(&filter_handle(doc, insert)?)
    else {
        return None;
    };
    let to_drawing = from_boundary(filter)
        .then(&Transform::from_matrix(filter.inverse_block_transform))
        .then(&crate::scene::render_graph::insert_transform(doc, ins));
    let to_boundary = crate::scene::inverse_affine(&to_drawing)?;
    Some(to_boundary.apply(Vector3::new(at.x, at.y, at.z)).z)
}

/// Front and back clipping planes (None = off) of an insert's clip.
pub fn set_insert_clip_depth(
    doc: &mut Document,
    insert: Handle,
    front: Option<Option<f64>>,
    back: Option<Option<f64>>,
) -> bool {
    let Some(spatial) = filter_handle(doc, insert) else {
        return false;
    };
    if let Some(ObjectType::SpatialFilter(f)) = doc.objects.get_mut(&spatial) {
        if let Some(front) = front {
            f.front_clip = front;
        }
        if let Some(back) = back {
            f.back_clip = back;
        }
    }
    true
}

/// A new clip boundary on an insert, replacing any old one. `boundary` is in
/// WCS (two points = rectangle corners); `inverted` hides what is inside,
/// stored as the reference stores it (the ring plus the drawn boundary).
pub fn set_insert_clip(
    doc: &mut Document,
    insert: Handle,
    boundary: &[[f64; 2]],
    inverted: bool,
    extents: ([f64; 2], [f64; 2]),
) -> bool {
    set_insert_clip_on(doc, insert, WorkingPlane::default(), boundary, inverted, extents)
}

/// [`set_insert_clip`] with `boundary` and `extents` in the coordinates of `plane`,
/// which the boundary is drawn on and looks out of.
pub fn set_insert_clip_on(
    doc: &mut Document,
    insert: Handle,
    plane: WorkingPlane,
    boundary: &[[f64; 2]],
    inverted: bool,
    extents: ([f64; 2], [f64; 2]),
) -> bool {
    use document::objects::{Dictionary, XRecord, XRecordEntry, XRecordValue};
    use document::types::{Matrix4, Vector2};
    let Some(document::EntityType::Insert(ins)) = doc.get_entity(insert) else {
        return false;
    };
    // The stored inverse is the inverse of the transform every consumer
    // composes the boundary back with — the base-point-aware instance
    // transform the render path uses. Storing the codec's base-ignoring
    // inverse would displace the ring by exactly -base on the next render.
    let forward = crate::scene::render_graph::insert_transform(doc, ins);
    let t = forward.matrix.m;
    let forward = glam::DMat4::from_cols_array_2d(&[
        [t[0][0], t[1][0], t[2][0], t[3][0]],
        [t[0][1], t[1][1], t[2][1], t[3][1]],
        [t[0][2], t[1][2], t[2][2], t[3][2]],
        [t[0][3], t[1][3], t[2][3], t[3][3]],
    ]);
    let inv = forward.inverse().to_cols_array_2d();
    let inverse = Matrix4 {
        m: [
            [inv[0][0], inv[1][0], inv[2][0], inv[3][0]],
            [inv[0][1], inv[1][1], inv[2][1], inv[3][1]],
            [inv[0][2], inv[1][2], inv[2][2], inv[3][2]],
            [inv[0][3], inv[1][3], inv[2][3], inv[3][3]],
        ],
    };
    let turned = inverted.then(|| crate::entities::inverted_clip::drawn_boundary(boundary));
    let boundary = turned.as_deref().unwrap_or(boundary);
    let existing_xdict = resolve_extension_dictionary(doc, insert);
    remove_insert_clip(doc, insert);

    // insert → extension dictionary → ACAD_FILTER → SPATIAL
    let xdict = match existing_xdict.filter(|h| {
        matches!(
            doc.objects.get(h),
            Some(ObjectType::Dictionary(_) | ObjectType::DictionaryWithDefault(_))
        )
    }) {
        Some(h) => h,
        None => {
            let h = doc.allocate_handle();
            let mut d = Dictionary::new();
            (d.handle, d.owner, d.hard_owner) = (h, insert, true);
            doc.objects.insert(h, ObjectType::Dictionary(d));
            if let Some(entity) = doc.get_entity_mut(insert) {
                entity.common_mut().xdictionary_handle = Some(h);
            }
            h
        }
    };
    let acad_filter = match dict_entry(doc, xdict, "ACAD_FILTER") {
        Some(h) => h,
        None => {
            let h = doc.allocate_handle();
            let mut d = Dictionary::new();
            (d.handle, d.owner, d.hard_owner) = (h, xdict, true);
            doc.objects.insert(h, ObjectType::Dictionary(d));
            match doc.objects.get_mut(&xdict) {
                Some(ObjectType::Dictionary(parent)) => parent.add_entry("ACAD_FILTER", h),
                Some(ObjectType::DictionaryWithDefault(parent)) => {
                    parent.entries.push(("ACAD_FILTER".to_string(), h))
                }
                _ => {}
            }
            h
        }
    };
    let stored: Vec<[f64; 2]> = if inverted {
        let inner = if boundary.len() == 2 {
            rectangle_corners(boundary[0], boundary[1])
        } else {
            boundary.to_vec()
        };
        inverted_ring(&inner, extents)
    } else {
        boundary.to_vec()
    };
    let spatial = doc.allocate_handle();
    let mut filter = SpatialFilter::new();
    filter.handle = spatial;
    filter.owner = acad_filter;
    filter.boundary_points = stored.iter().map(|p| Vector2::new(p[0], p[1])).collect();
    filter.inverse_block_transform = inverse;
    filter.clip_bound_transform = Matrix4::identity();
    if !plane.is_identity() {
        // A quarter turn leaves a trace of rounding, which would tell the matrix apart
        // from the normal and the origin kept beside it.
        let exact = |v: f64| if (v - v.round()).abs() < 1e-12 { v.round() } else { v };
        let axes = [plane.x, plane.y, plane.z].map(|axis| DVec3::from(axis.to_array().map(exact)));
        let row = |axis: DVec3| [axis.x, axis.y, axis.z, -axis.dot(plane.origin)];
        let [x, y, z] = axes.map(row);
        filter.clip_bound_transform = Matrix4 { m: [x, y, z, [0.0, 0.0, 0.0, 1.0]] };
        let vector = |at: DVec3| Vector3::new(at.x, at.y, at.z);
        (filter.normal, filter.origin) = (vector(axes[2]), vector(plane.origin));
    }
    doc.objects
        .insert(spatial, ObjectType::SpatialFilter(Box::new(filter)));
    match doc.objects.get_mut(&acad_filter) {
        Some(ObjectType::Dictionary(parent)) => parent.add_entry("SPATIAL", spatial),
        Some(ObjectType::DictionaryWithDefault(parent)) => {
            parent.entries.push(("SPATIAL".to_string(), spatial))
        }
        _ => {}
    }
    if inverted {
        let fdict = doc.ensure_extension_dictionary(spatial);
        let record = doc.allocate_handle();
        match doc.objects.get_mut(&fdict) {
            Some(ObjectType::Dictionary(d)) => d.add_entry(ROUNDTRIP, record),
            Some(ObjectType::DictionaryWithDefault(d)) => {
                d.entries.push((ROUNDTRIP.to_string(), record))
            }
            _ => {}
        }
        let mut x = XRecord::new();
        (x.handle, x.owner) = (record, fdict);
        x.cloning_flags = document::objects::DictionaryCloningFlags::KeepExisting;
        let point = |p: &[f64; 2]| XRecordEntry::new(10, XRecordValue::Point3D(p[0], p[1], 0.0));
        x.entries.push(XRecordEntry::string(102, INVERTED));
        x.entries.extend(boundary.iter().map(point));
        x.entries.push(XRecordEntry::string(102, INVERTED_COMPARE));
        x.entries.extend(stored.iter().map(point));
        doc.objects.insert(record, ObjectType::XRecord(x));
    }
    true
}

fn dict_entry(doc: &Document, dict: Handle, key: &str) -> Option<Handle> {
    let entries = match doc.objects.get(&dict)? {
        ObjectType::Dictionary(d) => &d.entries,
        ObjectType::DictionaryWithDefault(d) => &d.entries,
        _ => return None,
    };
    entries
        .iter()
        .find(|(k, _)| k.trim().eq_ignore_ascii_case(key))
        .map(|(_, h)| *h)
}

/// The clip boundary in the x and y of the drawing (see [`Clip::of`]).
#[cfg(test)]
fn world_clip_polygon_f64(sf: &SpatialFilter, ins: &Insert) -> Vec<[f64; 2]> {
    world_clip_polygon_for_transform(sf, &ins.get_transform())
}

/// The clip boundary of the block that `xform` places, in the x and y of the drawing.
pub fn world_clip_polygon_for_transform(sf: &SpatialFilter, xform: &Transform) -> Vec<[f64; 2]> {
    Clip::of(sf, xform).ring.iter().map(|at| [at.x, at.y]).collect()
}

/// Clip every wire in `wires` to the boundary `poly` (a closed ring in f32 XY,
/// world_offset-subtracted). Polylines are split into NaN-separated inside
/// runs; fill triangles are clipped against the polygon; snap / key vertices
/// outside the boundary are dropped. Wires left with no geometry are removed.
pub fn clip_wires(wires: &mut Vec<WireModel>, poly: &[[f64; 2]]) {
    Clip::on_plan(poly).clip_wires(wires);
}

fn clip_all(wires: &mut Vec<WireModel>, clip: &Clip) {
    // A large clipped reference may stand for millions of wires, most of
    // which disappear at the boundary. Expand and clip one batch at a time
    // instead of keeping every translated copy alive until the final retain.
    #[cfg(not(target_arch = "wasm32"))]
    if wires.len() >= 8192 && !crate::scene::Scene::low_memory_viewing() {
        use crate::par::prelude::*;

        const BATCH: usize = 512;
        if wires.iter().any(|wire| wire.stub().is_some()) {
            // Ordered chunks preserve draw order, including all the children
            // of a nested copy at its original position. No estimated box can
            // discard a curved stroke, a glyph or a snap at the boundary.
            *wires = std::mem::take(wires)
                .into_par_iter()
                .chunks(BATCH)
                .flat_map_iter(|mut batch| {
                    clip_serial(&mut batch, clip);
                    batch
                })
                .collect();
        } else {
            // Without copies, clip in place and compact the input once.
            wires
                .par_chunks_mut(BATCH)
                .for_each(|batch| clip_materialized(batch, clip));
            wires.retain(has_clipped_geometry);
        }
        return;
    }
    clip_serial(wires, clip);
}

fn clip_serial(wires: &mut Vec<WireModel>, clip: &Clip) {
    // A repeated block copy arrives as a stub over the shared prototype with no
    // points of its own; it has to become real geometry before it can be cut,
    // or the clipped copy shows nothing at all.
    if let std::borrow::Cow::Owned(expanded) =
        crate::scene::model::instance_model::expand_stubs(wires)
    {
        *wires = expanded;
    }
    clip_materialized(wires, clip);
    wires.retain(has_clipped_geometry);
}

fn has_clipped_geometry(wire: &WireModel) -> bool {
    !wire.points.is_empty() || !wire.fill_tris.is_empty() || !wire.text_verts.is_empty()
}

/// The part of a convex polygon where `depth`, linear over it, is not negative; `between`
/// gives the point at a share of the way from one to another.
pub(in crate::scene) fn keep_within<T: Copy>(
    polygon: &[T],
    depth: impl Fn(&T) -> f64,
    between: impl Fn(&T, &T, f64) -> T,
) -> Vec<T> {
    let mut kept = Vec::with_capacity(polygon.len() + 1);
    let Some(mut from) = polygon.last() else {
        return kept;
    };
    for to in polygon {
        let (start, end) = (depth(from), depth(to));
        if (start >= 0.0) != (end >= 0.0) {
            kept.push(between(from, to, start / (start - end)));
        }
        if end >= 0.0 {
            kept.push(*to);
        }
        from = to;
    }
    kept
}

fn clip_materialized(wires: &mut [WireModel], clip: &Clip) {
    let clip = &*clip.holding(wires.iter().flat_map(|wire| {
        let beside = DVec3::new(1.0, 1.0, 0.0) * reach(wire);
        points_of(wire).flat_map(move |at| {
            let at = clip.place(at);
            [at - beside, at + beside].map(|at| clip.point_at(at))
        })
    }));
    let cutter = WireCutter::new(clip);
    for w in wires.iter_mut() {
        cutter.cut(w);
    }
}

/// Reconstruct an absolute-f64 wire point from its high/low pair, NaN-safe.
fn abs(hi: [f32; 3], lo: [f32; 3]) -> [f64; 3] {
    [
        hi[0] as f64 + lo[0] as f64,
        hi[1] as f64 + lo[1] as f64,
        hi[2] as f64 + lo[2] as f64,
    ]
}

/// A clip boundary made ready to cut wires.
struct WireCutter<'a> {
    clip: &'a Clip,
    origin: DVec3,
    lpoly: Vec<[f32; 2]>,
    pieces: std::cell::OnceCell<Vec<Vec<[f32; 2]>>>,
    bounds: Option<ClipBounds>,
    boundary: Vec<Curve>,
}

impl<'a> WireCutter<'a> {
    fn new(clip: &'a Clip) -> Self {
        // Clip in a frame relative to the boundary's first vertex: the wire points
        // arrive as absolute coordinates (double-single high+low), which at UTM
        // scale are ~5.7e6 and lose ~0.5 m in f32. Subtracting the f64 reference
        // makes every coordinate small, so the f32 Sutherland–Hodgman math is exact;
        // the reference is added back afterwards and re-split into the high/low pair
        // the relative-to-eye renderer expects.
        let origin = clip.origin();
        let sides = clip.sides();
        let boundary: Vec<Curve> = sides
            .iter()
            .zip(sides.iter().cycle().skip(1))
            .filter(|(start, end)| start[0].is_finite() && end[0].is_finite())
            .map(|(&start, &end)| Curve::Line(Line { start, end }))
            .collect();
        Self {
            clip,
            origin,
            lpoly: clip.sides_from(origin),
            pieces: std::cell::OnceCell::new(),
            bounds: ClipBounds::new(clip.outline.as_slice()),
            boundary,
        }
    }

    fn local(&self, at: [f64; 3]) -> [f32; 3] {
        (self.clip.place(at.into()) - self.origin).as_vec3().to_array()
    }

    fn world(&self, at: [f32; 3]) -> [f64; 3] {
        self.clip.point_at(glam::Vec3::from(at).as_dvec3() + self.origin).to_array()
    }

    fn shows(&self, at: [f64; 3]) -> bool {
        let [x, y, _] = self.local(at);
        lies_inside([x, y], &self.lpoly) && self.clip.reaches(at.into())
    }

    fn cut(&self, w: &mut WireModel) {
        let clip = self.clip;
        // A wire the boundary does not touch keeps its geometry as it is, and
        // with it the curve a circle or an arc is drawn from. One that is cut
        // becomes a plain polyline, so take fine enough points first.
        let untouched = match wire_position(w, clip, self.bounds.as_ref()) {
            ClipPosition::Outside => {
                // The caller compacts the batch in draw order. Do not detach
                // the prototype's shared point storage just to clear it.
                *w = WireModel::default();
                return;
            }
            ClipPosition::Inside => true,
            ClipPosition::Cut => false,
        };
        if !untouched {
            w.resample_plot_curve(None);
        }
        let keep_marker = w.point_marker.as_deref().copied().map(|marker| {
            let at = clip.place(marker.origin);
            contains(&self.boundary, [at.x, at.y], Tolerance::default()) && clip.reaches(marker.origin)
        });
        if keep_marker == Some(false) {
            w.points.clear();
            w.points_low.clear();
            w.pattern_stations.clear();
            w.point_marker = None;
        } else if keep_marker.is_none() && !untouched && !w.points.is_empty() {
            self.cut_path(w);
        }
        if !untouched && !w.fill_tris.is_empty() {
            self.cut_fills(w);
        }
        // Clip SDF text: keep each four-corner glyph quad whose
        // centroid is inside the boundary. Whole-glyph granularity so block-
        // instance text is bounded by the xclip region instead of bleeding past
        // it — the stroke path clips per-segment, but per-glyph reads cleanly.
        if !untouched && !w.text_verts.is_empty() {
            self.cut_text(w);
        }
        // A short surviving stroke can otherwise keep the entire uncut
        // reference's snap buffers alive in every resident view.
        if !has_clipped_geometry(w) {
            return;
        }
        self.trim_snaps(w);
        if untouched {
            return;
        }
        w.aabb = drawn_box(w);
    }

    /// Cut the line work of a wire the boundary crosses, and the band of a
    /// wide one.
    fn cut_path(&self, w: &mut WireModel) {
        let Self { clip, origin, ref lpoly, .. } = *self;
        // Absolute → local f32 (NaN separators preserved).
        let points: Vec<[f32; 3]> = (0..w.points.len())
            .map(|i| {
                let hi = w.points[i];
                if !hi[0].is_finite() || !hi[1].is_finite() {
                    return NAN3;
                }
                let lo = w.points_low.get(i).unwrap_or([0.0; 3]);
                self.local(abs(hi, lo))
            })
            .collect();
        let far = origin.length();
        let wide = areas_cut_aslant(w, &points, far, clip.turn.is_none(), lpoly);
        if wide.whole {
            // The middle stays for what snaps to it, too thin to show.
            w.world_width *= 1e-3;
            w.taper_widths.iter_mut().for_each(|width| *width *= 1e-3);
        }
        let station_data = pattern_station_values(&w.pattern_stations, w.points.len());
        let source_length = station_data.map(|(_, source_length)| source_length);
        let station_map = decode_pattern_station_map(&w.pattern_stations, w.points.len());
        let has_taper =
            !w.taper_widths.is_empty() && w.taper_widths.len() == w.points.len();
        let taper_data = has_taper.then_some(w.taper_widths.as_slice());
        let placed = |i: usize| {
            DVec3::from(abs(w.points[i], w.points_low.get(i).unwrap_or([0.0; 3])))
        };
        let stretches = |i: usize| {
            let ends = [placed(i), placed(i + 1)];
            let shown = clip.stretches(ends, [points[i], points[i + 1]], lpoly);
            match wide.taken.get(&i) {
                Some(taken) => without(shown, taken),
                None => shown,
            }
        };
        let (clipped, clipped_stations, clipped_segments, clipped_taper_widths) =
            clip_polyline_stationed(
                &points,
                stretches,
                station_data.map(|(stations, _)| stations),
                station_map
                    .as_ref()
                    .map(|map| map.point_segments.as_slice()),
                taper_data,
            );
        // Local → absolute, re-split into double-single high/low.
        let mut hi = Vec::with_capacity(clipped.len());
        let mut lo = Vec::with_capacity(clipped.len());
        for p in clipped {
            if !p[0].is_finite() || !p[1].is_finite() {
                hi.push(NAN3);
                lo.push([0.0; 3]);
                continue;
            }
            let [(hx, lx), (hy, ly), (hz, lz)] = self.world(p).map(split_ds);
            hi.push([hx, hy, hz]);
            lo.push([lx, ly, lz]);
        }
        w.points = hi.into();
        w.points_low = lo.into();
        w.dash_closure = Default::default();
        if let Some(source_length) = source_length {
            w.pattern_stations = encode_pattern_stations(
                clipped_stations,
                source_length,
                &clipped_segments,
                station_map
                    .as_ref()
                    .map_or(&[], |map| map.pieces.as_slice()),
            );
        } else {
            w.pattern_stations.clear();
        }
        w.taper_widths = if has_taper {
            clipped_taper_widths
        } else {
            Vec::new()
        };
        w.clear_tangent_geometry();
        if !wide.corners.is_empty() {
            // Cut as any fill, below.
            let fills = w.fill_tris.len();
            w.fill_tris_low.resize(fills, [0.0; 3]);
            for corner in wide.corners {
                let [(hx, lx), (hy, ly), (hz, lz)] = self.world(corner).map(split_ds);
                w.fill_tris.push([hx, hy, hz]);
                w.fill_tris_low.push([lx, ly, lz]);
            }
        }
    }

    fn cut_fills(&self, w: &mut WireModel) {
        let corners = (0..w.fill_tris.len()).map(|i| {
            let hi = w.fill_tris[i];
            let lo = w.fill_tris_low.get(i).copied().unwrap_or([0.0; 3]);
            DVec3::from(abs(hi, lo))
        });
        let corners = self.clip.triangles_within(corners.collect());
        let corners: Vec<[f32; 3]> = corners.into_iter().map(|at| self.local(at.into())).collect();
        let pieces = self.pieces.get_or_init(|| convex_pieces(&self.lpoly));
        let clipped = clip_triangles(&corners, pieces);
        let mut hi = Vec::with_capacity(clipped.len());
        let mut lo = Vec::with_capacity(clipped.len());
        for p in clipped {
            let [(hx, lx), (hy, ly), (hz, lz)] = self.world(p).map(split_ds);
            hi.push([hx, hy, hz]);
            lo.push([lx, ly, lz]);
        }
        w.fill_tris = hi;
        w.fill_tris_low = lo;
    }

    fn cut_text(&self, w: &mut WireModel) {
        let mut kept = Vec::with_capacity(w.text_verts.len());
        let mut stays = Vec::with_capacity(w.text_verts.len() / 4);
        for quad in w.text_verts.as_chunks::<4>().0 {
            let corners = quad.iter().map(|v| DVec3::from(abs(v.pos, v.pos_low)));
            let middle = corners.sum::<DVec3>() / quad.len() as f64;
            stays.push(self.shows(middle.to_array()));
            if stays.last() == Some(&true) {
                kept.extend_from_slice(quad);
            }
        }
        if stays.contains(&false) && !w.searchable_text.is_empty() {
            w.searchable_text = runs_left(w, &stays);
        }
        w.text_verts = kept;
    }

    /// Drop the snap points that are cut off.
    fn trim_snaps(&self, w: &mut WireModel) {
        w.key_vertices.retain(|v| self.shows(*v));
        trim_clipped(&mut w.key_vertices);
        if let Some(p) = w.implicit_node_snap() {
            if !self.shows(p.to_array()) {
                w.node_snap_from_dot = false;
            }
        }
        if !w.snap_pts.is_empty() {
            let geom = w.geom_mut();
            if let Some(extras) = geom.extras.as_deref_mut() {
                extras.snap_pts.retain(|(p, _)| self.shows(p.to_array()));
                trim_clipped(&mut extras.snap_pts);
                if extras.is_empty() {
                    geom.extras = None;
                }
            }
        }
    }
}

/// AABB from surviving points + fills, then fold in the surviving glyph
/// quads so a text-only wire keeps a tight (non-degenerate) pick box.
fn drawn_box(w: &WireModel) -> [f32; 4] {
    let mut bb = recompute_aabb(&w.points, &w.fill_tris);
    if !w.text_verts.is_empty() {
        let (mut nx, mut ny, mut xx, mut xy) = if bb == [0.0; 4] {
            (f32::MAX, f32::MAX, f32::MIN, f32::MIN)
        } else {
            (bb[0], bb[1], bb[2], bb[3])
        };
        for v in &w.text_verts {
            nx = nx.min(v.pos[0]);
            ny = ny.min(v.pos[1]);
            xx = xx.max(v.pos[0]);
            xy = xy.max(v.pos[1]);
        }
        if nx <= xx {
            bb = [nx, ny, xx, xy];
        }
    }
    bb
}

/// The runs of a text some of whose glyph quads are cut off (`stays` tells for each):
/// what a writer of text would write of it. A text whose letters are not drawn one
/// by one, in the order they are written, keeps its runs.
pub(in crate::scene) fn runs_left(wire: &WireModel, stays: &[bool]) -> Vec<SearchableTextRun> {
    let quads: Vec<_> = wire.text_verts.as_chunks::<4>().0.iter().zip(stays).collect();
    // A bar under or over the letters is a corner of the atlas, stretched.
    let glyphs: Vec<_> = quads.into_iter().filter(|(quad, _)| quad[0].uv != quad[2].uv).collect();
    let letters = |run: &SearchableTextRun| -> Vec<usize> {
        run.text.char_indices().filter(|(_, c)| !c.is_whitespace()).map(|(at, _)| at).collect()
    };
    let written: usize = wire.searchable_text.iter().map(|run| letters(run).len()).sum();
    // Hebrew and Arabic run the other way, and the scripts up to Thai join letters.
    let one_by_one = |run: &SearchableTextRun| {
        !run.text.chars().any(|c| matches!(c, '\u{590}'..='\u{109F}' | '\u{FB1D}'..='\u{FEFC}'))
    };
    if written != glyphs.len() || !wire.searchable_text.iter().all(one_by_one) {
        return wire.searchable_text.clone();
    }
    let corner = |quad: &[crate::display::text_vertex::TextVertex; 4], i: usize| {
        DVec3::from(quad[i].pos.map(f64::from)) + DVec3::from(quad[i].pos_low.map(f64::from))
    };
    let mut left = Vec::new();
    let mut rest = glyphs.as_slice();
    for run in &wire.searchable_text {
        let letters = letters(run);
        let (own, others) = rest.split_at(letters.len());
        rest = others;
        if own.iter().all(|(_, stays)| **stays) {
            left.push(run.clone());
            continue;
        }
        let mut first = 0;
        for part in own.split(|(_, stays)| !**stays) {
            let last = first + part.len();
            if let [(start, _), ..] = part {
                let (end, _) = part[part.len() - 1];
                let along = (corner(start, 1) - corner(start, 0)).normalize_or_zero();
                let further = (corner(start, 0) - corner(own[0].0, 0)).dot(along);
                let ends = letters.get(last).copied().unwrap_or(run.text.len());
                left.push(SearchableTextRun {
                    text: run.text[letters[first]..ends].trim_end().to_string(),
                    origin: (DVec3::from(run.origin) + along * further).to_array(),
                    adv_width: (corner(end, 1) - corner(start, 0)).dot(along) as f32,
                    ..run.clone()
                });
            }
            first = last + 1;
        }
    }
    left
}

fn trim_clipped<T>(values: &mut Vec<T>) {
    if values.capacity() >= 128 && values.len() <= values.capacity() / 2 {
        values.shrink_to_fit();
    }
}

enum ClipPosition {
    Outside,
    Inside,
    Cut,
}

struct ClipBounds {
    min: [f64; 2],
    max: [f64; 2],
}

impl ClipBounds {
    fn new(poly: &[[f64; 2]]) -> Option<Self> {
        let mut min = *poly.first()?;
        let mut max = min;
        for point in poly {
            for axis in 0..2 {
                let v = point[axis];
                if !v.is_finite() {
                    return None;
                }
                min[axis] = min[axis].min(v);
                max[axis] = max[axis].max(v);
            }
        }
        Some(Self { min, max })
    }

    // The local f32 clipper interpolates between the endpoints. Keep a
    // margin for rounding in the local frame and the high/low split.
    fn disjoint(&self, lo: [f64; 2], hi: [f64; 2]) -> bool {
        (0..2).any(|axis| {
            let a = self.min[axis];
            let b = self.max[axis];
            let span = b.max(hi[axis]) - a.min(lo[axis]);
            let margin =
                32. * (f32::EPSILON as f64 * span.max(1.) + f64::EPSILON * a.abs().max(b.abs()));
            hi[axis] < a - margin || lo[axis] > b + margin
        })
    }

    // Display chords alone cannot reject an arc. Include every curve
    // resample_plot_curve can add, even when the displayed run is coarse.
    // `clip` tells where the boundary these are the bounds of sees a point.
    fn misses_stroke(
        &self,
        wire: &WireModel,
        clip: &Clip,
        mut lo: [f64; 2],
        mut hi: [f64; 2],
    ) -> bool {
        use crate::display::wire_model::TangentGeom;
        if !self.disjoint(lo, hi) {
            return false;
        }
        for curve in &wire.tangent_geoms {
            let (center, r) = match *curve {
                TangentGeom::Line { .. } => continue,
                TangentGeom::Circle { center, radius } => {
                    (center.map(f64::from), radius.abs() as f64)
                }
                // Even for non-orthogonal axes each normalized axis
                // contributes at most one radius in either coordinate.
                TangentGeom::Arc { center, radius, .. }
                | TangentGeom::PlanarCircle { center, radius, .. } => {
                    (center, 2. * radius.abs())
                }
                TangentGeom::PlanarEllipse { .. } => return false,
            };
            let DVec3 { x, y, .. } = clip.place(center.into());
            if !(x.is_finite() && y.is_finite() && r.is_finite()) {
                return false;
            }
            lo = [lo[0].min(x - r), lo[1].min(y - r)];
            hi = [hi[0].max(x + r), hi[1].max(y + r)];
        }
        self.disjoint(lo, hi)
    }
}

/// All that a wire draws, as points of the drawing; non-finite ones separate its runs.
fn points_of(wire: &WireModel) -> impl Iterator<Item = DVec3> + '_ {
    let point = |high: [f32; 3], low: Option<[f32; 3]>| {
        DVec3::from(high.map(f64::from)) + DVec3::from(low.unwrap_or_default().map(f64::from))
    };
    let line = (0..wire.points.len()).map(move |i| point(wire.points[i], wire.points_low.get(i)));
    let fill = wire.fill_tris.iter().enumerate();
    let fill = fill.map(move |(i, at)| point(*at, wire.fill_tris_low.get(i).copied()));
    let text = wire.text_verts.iter().map(move |vert| point(vert.pos, Some(vert.pos_low)));
    line.chain(fill).chain(text)
}

/// Where all that `wire` draws lies beside the outline of `clip`, whose bounds are
/// `bounds`. Judged by the box around the wire, so `Cut` may also mean "near an edge".
fn wire_position(wire: &WireModel, clip: &Clip, bounds: Option<&ClipBounds>) -> ClipPosition {
    let poly = clip.sides();
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    // How far inside its front and its back plane the wire lies, at least and at most.
    let mut depths = vec![[f64::MAX, f64::MIN]; clip.depth.len()];
    for at in points_of(wire) {
        for (wall, [least, most]) in clip.depth.iter().zip(&mut depths) {
            let depth = wall.depth(at);
            if depth.is_finite() {
                (*least, *most) = (least.min(depth), most.max(depth));
            }
        }
        let at = clip.place(at);
        for axis in 0..2 {
            let v = at[axis];
            if v.is_finite() {
                lo[axis] = lo[axis].min(v);
                hi[axis] = hi[axis].max(v);
            }
        }
    }
    if lo[0] > hi[0] || lo[1] > hi[1] {
        return ClipPosition::Cut;
    }
    // The width of a wide line, and the bulge of a curve past its chords.
    let mut pad = reach(wire);
    let flat = wire.tangent_geoms.is_empty();
    if !flat {
        let deep = depths.iter().fold(0.0, |deep: f64, [least, most]| deep.max(most - least));
        pad += 0.02 * (hi[0] - lo[0]).max(hi[1] - lo[1]).max(deep);
    }
    if flat && wire.point_marker.is_none() && depths.iter().any(|[_, most]| *most < 0.0) {
        return ClipPosition::Outside;
    }
    let within = depths.iter().all(|[least, _]| *least >= pad);
    let (lo, hi) = (lo.map(|v| v - pad), hi.map(|v| v + pad));
    if wire.point_marker.is_none()
        && wire.fill_tris.is_empty()
        && wire.text_verts.is_empty()
        && bounds.is_some_and(|b| b.misses_stroke(wire, clip, lo, hi))
    {
        return ClipPosition::Outside;
    }
    if within && box_lies_inside(lo, hi, poly) {
        ClipPosition::Inside
    } else {
        ClipPosition::Cut
    }
}

/// Whether the box from `lo` to `hi` lies inside the closed ring `poly`, clear of
/// its edges. Non-finite points separate the rings of one that has more.
pub(in crate::scene) fn box_lies_inside(lo: [f64; 2], hi: [f64; 2], poly: &[[f64; 2]]) -> bool {
    let edge_meets_box = |a: [f64; 2], b: [f64; 2]| {
        if !(a[0].is_finite() && b[0].is_finite()) {
            return false;
        }
        let (mut from, mut to) = (0.0f64, 1.0f64);
        for axis in 0..2 {
            let step = b[axis] - a[axis];
            if step == 0.0 {
                if a[axis] < lo[axis] || a[axis] > hi[axis] {
                    return false;
                }
                continue;
            }
            let (t0, t1) = ((lo[axis] - a[axis]) / step, (hi[axis] - a[axis]) / step);
            from = from.max(t0.min(t1));
            to = to.min(t0.max(t1));
        }
        from <= to
    };
    let edges = || poly.iter().copied().zip(poly.iter().copied().cycle().skip(1));
    if edges().any(|(a, b)| edge_meets_box(a, b)) {
        return false;
    }
    // No edge meets the box, so one point answers for all of it.
    let [x, y] = lo;
    edges()
        .filter(|(a, b)| (a[1] > y) != (b[1] > y))
        .filter(|(a, b)| x < a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
        .count()
        % 2
        == 1
}

/// Double-single split of an f64 into (high, low) f32 — mirrors
/// `WireModel::split_ds` so clipped points match the renderer's reconstruction.
fn split_ds(v: f64) -> (f32, f32) {
    let high = v as f32;
    (high, (v - high as f64) as f32)
}

/// Build the visible clip-boundary frame (XCLIPFRAME 1/2) as a closed ring
/// over the world-space boundary polygon. The frame is display chrome for the
/// clipped INSERT: it rides the insert's resolved colour / line weight and is
/// deliberately NOT clipped — it *is* the boundary.
pub fn frame_wire(
    ring: &[DVec3],
    name: String,
    color: [f32; 4],
    selected: bool,
    line_weight_px: f32,
) -> WireModel {
    let mut hi = Vec::with_capacity(ring.len() + 1);
    let mut lo = Vec::with_capacity(ring.len() + 1);
    for at in ring.iter().chain(std::iter::once(&ring[0])) {
        let [(hx, lx), (hy, ly), (hz, lz)] = at.to_array().map(split_ds);
        hi.push([hx, hy, hz]);
        lo.push([lx, ly, lz]);
    }
    WireModel {
        name: name.into(),
        color,
        selected,
        line_weight_px,
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: hi.into(),
            points_low: lo.into(),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Clip a hatch fill boundary to `poly`.
///
/// `boundary` is a hatch's NaN-separated loops in f32 offsets from
/// `world_origin` (the [`HatchModel`](crate::scene::model::hatch_model::HatchModel)
/// representation); `poly` is the clip ring in absolute world coordinates.
/// The ring is lowered into the loops' `world_origin`-relative space in f64
/// first, so the clip keeps its precision far from the origin (at UTM
/// northings an absolute f32 is only good to half a unit). Each loop is
/// intersected with the clip polygon independently — the even-odd island
/// structure is preserved because intersecting every loop with the same
/// region distributes over the even-odd fill. Returns the clipped loops in
/// offsets from `world_origin`; empty if nothing survives.
pub fn clip_hatch_boundary(
    boundary: &[[f32; 2]],
    world_origin: [f64; 2],
    poly: &[[f64; 2]],
) -> Vec<[f32; 2]> {
    if poly.len() < 3 {
        return boundary.to_vec();
    }
    let local: Vec<[f32; 2]> = poly
        .iter()
        .map(|p| [(p[0] - world_origin[0]) as f32, (p[1] - world_origin[1]) as f32])
        .collect();
    let mut loops: Vec<&[[f32; 2]]> = Vec::new();
    let mut i = 0;
    while i < boundary.len() {
        if !boundary[i][0].is_finite() || !boundary[i][1].is_finite() {
            i += 1;
            continue;
        }
        let start = i;
        while i < boundary.len() && boundary[i][0].is_finite() && boundary[i][1].is_finite() {
            i += 1;
        }
        if i - start >= 3 {
            loops.push(&boundary[start..i]);
        }
    }
    let mut out: Vec<[f32; 2]> = Vec::new();
    if is_convex(poly) {
        for ring in loops {
            let clipped = clip_polygon_2d(ring, &local);
            if clipped.len() >= 3 {
                if !out.is_empty() {
                    out.push([f32::NAN, f32::NAN]);
                }
                out.extend(clipped);
            }
        }
    } else {
        for clipped in ocs_geom::geom2d::intersect_rings_even_odd_f32(&loops, &local) {
            if !out.is_empty() {
                out.push([f32::NAN, f32::NAN]);
            }
            out.extend(clipped);
        }
    }
    out
}

/// The points of the outline of a fill, seen from above, that lies `height` high.
pub(in crate::scene) fn fill_points(
    outline: &[[f32; 2]],
    [x, y]: [f64; 2],
    height: Option<f64>,
) -> impl Iterator<Item = DVec3> + '_ {
    let place = move |at: &[f32; 2]| {
        DVec3::new(x + f64::from(at[0]), y + f64::from(at[1]), height.unwrap_or(0.0))
    };
    outline.iter().map(place)
}

/// Cuts a hatch to what shows of it through the clipped blocks it is in: the boundaries
/// that look straight down, and those that do not or have a depth. `false` when nothing
/// does.
pub(in crate::scene) fn clip_hatch(
    hatch: &mut crate::scene::model::hatch_model::HatchModel,
    clips: &[Clip],
    turned: &[Clip],
) -> bool {
    use std::sync::Arc;
    if !clips.is_empty() || !turned.is_empty() {
        // The colours of a gradient stay where they are.
        hatch.keep_gradient_outline();
    }
    let height = hatch.lies_level().then(|| f64::from(hatch.plane_height()([0.0; 2])));
    clips.iter().chain(turned).all(|clip| {
        let ground = |z: f64| WorkingPlane { origin: DVec3::Z * z, ..WorkingPlane::default() };
        let clip = clip.holding(fill_points(&hatch.boundary, hatch.world_origin, height));
        // What it shows of the plane of a fill that lies level, as exact as that is kept.
        let outline = height.and_then(|z| match clip.plan_outline() {
            Some(outline) => Some(outline.to_vec()),
            None => clip.outline_on(&ground(z)),
        });
        let Some(outline) = outline else {
            // Seen from above it may have no area: it is cut in its own plane.
            return clip.cut_hatch(hatch);
        };
        hatch.boundary =
            Arc::new(clip_hatch_boundary(&hatch.boundary, hatch.world_origin, &outline));
        // The plane-local outline is a second copy of the boundary
        // that viewport plotting prefers; rebuild it from the
        // clipped outline or the XCLIP is lost there. (#1508)
        hatch.fill_plane_boundary = hatch.fill_plane.map(|plane| {
            let origin = DVec3::from_array(plane.origin);
            let (x_axis, y_axis) =
                (DVec3::from_array(plane.x_axis), DVec3::from_array(plane.y_axis));
            let in_plane = |&[x, y]: &[f32; 2]| {
                if x.is_nan() || y.is_nan() {
                    return [f32::NAN, f32::NAN];
                }
                let world = DVec3::new(
                    hatch.world_origin[0] + x as f64,
                    hatch.world_origin[1] + y as f64,
                    origin.z,
                );
                let local = world - origin;
                [local.dot(x_axis) as f32, local.dot(y_axis) as f32]
            };
            Arc::new(hatch.boundary.iter().map(in_plane).collect())
        });
        !hatch.boundary.is_empty()
    })
}

/// Whether a closed ring goes around once and turns to the same side all along.
fn is_convex(ring: &[[f64; 2]]) -> bool {
    let n = ring.len();
    let side = |i: usize| glam::DVec2::from(ring[(i + 1) % n]) - glam::DVec2::from(ring[i % n]);
    let corners = || (0..n).map(|i| (side(i), side(i + 1)));
    let to_one_side = corners().all(|(a, b)| a.perp_dot(b) >= 0.0)
        || corners().all(|(a, b)| a.perp_dot(b) <= 0.0);
    let turn: f64 = corners().map(|(a, b)| a.angle_to(b)).filter(|turn| turn.is_finite()).sum();
    // Points in line turn back on themselves, and have nothing inside.
    let area = corners().any(|(a, b)| a.perp_dot(b) != 0.0);
    n >= 3 && to_one_side && area && turn.abs() < 3.0 * std::f64::consts::PI
}

/// Where a slit joins two rings of an outline, as it does those of an inverted clip: it runs
/// there and back, and is no side of either. `None` when it has none.
fn slit_of(outline: &[[f64; 2]]) -> Option<(usize, usize)> {
    let n = outline.len();
    // Two triangles and what comes back.
    if n < 8 {
        return None;
    }
    let at = |i: usize| glam::DVec2::from(outline[i % n]);
    let (lo, hi) = (0..n).map(at).fold((at(0), at(0)), |(lo, hi), at| (lo.min(at), hi.max(at)));
    let near = 1e-5 * (hi - lo).max_element();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|i, j| at(*i).x.total_cmp(&at(*j).x));
    let pairs = order.iter().enumerate().flat_map(|(k, &i)| {
        let level = order[k + 1..].iter().take_while(move |j| at(**j).x - at(i).x <= near);
        level.flat_map(move |&j| [(i, j), (j, i)])
    });
    // It goes out from the first of a pair and comes back to the second.
    let slit = |(from, to): &(usize, usize)| {
        let between = (to + n - from) % n;
        at(*from).distance(at(*to)) <= near
            && (5..=n - 3).contains(&between)
            && at(from + 1).distance(at(to + n - 1)) <= near
            && at(*from).distance(at(from + 1)) > near
    };
    // From its other end the corner it comes back to would stand for the one it leaves.
    pairs.filter(slit).min_by_key(|(from, to)| from > to)
}

/// The rings that a slit joins in an outline.
fn without_slit(outline: &[[f64; 2]], (from, to): (usize, usize)) -> Vec<Vec<[f64; 2]>> {
    let n = outline.len();
    let ring = |first: usize, points: usize| -> Vec<[f64; 2]> {
        (first..first + points).map(|i| outline[i % n]).collect()
    };
    let between = (to + n - from) % n;
    let rings = [ring(from + 1, between - 2), ring(to + 1, n - between)];
    let split = |ring: Vec<[f64; 2]>| match slit_of(&ring) {
        Some(slit) => without_slit(&ring, slit),
        None => vec![ring],
    };
    rings.into_iter().flat_map(split).collect()
}

/// Splits closed rings into convex pieces with disjoint interiors, by the even-odd rule:
/// a convex ring itself, otherwise triangles.
fn convex_parts(rings: Vec<Vec<[f64; 2]>>) -> Vec<Vec<[f64; 2]>> {
    match &rings[..] {
        [ring] if is_convex(ring) => rings,
        _ => {
            let (points, triangles) = ocs_geom::geom2d::triangulate_rings(&rings);
            triangles.iter().map(|corners| corners.map(|index| points[index]).to_vec()).collect()
        }
    }
}

/// The sides of closed rings.
fn sides_of(rings: &[Vec<[f64; 2]>]) -> Vec<[glam::DVec2; 2]> {
    let sides = |ring: &Vec<[f64; 2]>| {
        let next = ring.iter().cycle().skip(1);
        let side = |(a, b): (&[f64; 2], &[f64; 2])| [*a, *b].map(glam::DVec2::from);
        ring.iter().zip(next).map(side).collect::<Vec<_>>()
    };
    rings.iter().flat_map(sides).collect()
}

/// The rings that non-finite points separate, open.
fn rings_of(sides: &[[f64; 2]]) -> Vec<Vec<[f64; 2]>> {
    let rings = sides.split(|at| !at[0].is_finite()).filter(|ring| ring.len() >= 3);
    let open = |ring: &[[f64; 2]]| match ring {
        [first, rest @ .., last] if first == last => [&[*first], rest].concat(),
        _ => ring.to_vec(),
    };
    rings.map(open).collect()
}

/// [`convex_parts`] of the sides of a boundary: the Sutherland–Hodgman clips below are
/// exact only against a convex clip.
fn convex_pieces(sides: &[[f32; 2]]) -> Vec<Vec<[f32; 2]>> {
    let sides: Vec<[f64; 2]> = sides.iter().map(|at| at.map(f64::from)).collect();
    let single = |part: Vec<[f64; 2]>| part.iter().map(|at| at.map(|v| v as f32)).collect();
    convex_parts(rings_of(&sides)).into_iter().map(single).collect()
}

/// Sutherland–Hodgman clip of a closed 2D polygon `subject` against the convex
/// polygon `clip` (see [`convex_pieces`] for a concave one).
fn clip_polygon_2d(subject: &[[f32; 2]], clip: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let n = clip.len();
    let mut area2 = 0.0f32;
    let mut j = n - 1;
    for i in 0..n {
        area2 += clip[j][0] * clip[i][1] - clip[i][0] * clip[j][1];
        j = i;
    }
    let ccw = area2 > 0.0;

    let mut output: Vec<[f32; 2]> = subject.to_vec();
    let mut j = n - 1;
    for i in 0..n {
        if output.is_empty() {
            break;
        }
        let (a, b) = (clip[j], clip[i]);
        j = i;
        let inside = |p: &[f32; 2]| {
            let cr = (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
            if ccw {
                cr >= 0.0
            } else {
                cr <= 0.0
            }
        };
        let input = std::mem::take(&mut output);
        let len = input.len();
        for k in 0..len {
            let cur = input[k];
            let prev = input[(k + len - 1) % len];
            let cur_in = inside(&cur);
            let prev_in = inside(&prev);
            if cur_in {
                if !prev_in {
                    output.push(line_cross_2d(prev, cur, a, b));
                }
                output.push(cur);
            } else if prev_in {
                output.push(line_cross_2d(prev, cur, a, b));
            }
        }
    }
    output
}

fn line_cross_2d(p0: [f32; 2], p1: [f32; 2], a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    let r = (p1[0] - p0[0], p1[1] - p0[1]);
    let s = (b[0] - a[0], b[1] - a[1]);
    let denom = r.0 * s.1 - r.1 * s.0;
    let t = if denom.abs() < 1e-12 {
        0.0
    } else {
        ((a[0] - p0[0]) * s.1 - (a[1] - p0[1]) * s.0) / denom
    };
    [p0[0] + r.0 * t, p0[1] + r.1 * t]
}

/// Ray-cast point-in-polygon test for a closed ring.
pub(in crate::scene) fn point_in_poly(x: f32, y: f32, poly: &[[f32; 2]]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = (poly[i][0], poly[i][1]);
        let (xj, yj) = (poly[j][0], poly[j][1]);
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Clip a NaN-separated polyline to `poly`, returning a NaN-separated polyline
/// of only the inside portions.
#[cfg(test)]
fn clip_polyline(pts: &[[f32; 3]], poly: &[[f32; 2]]) -> Vec<[f32; 3]> {
    let stretches = |i: usize| clip_segment_params(pts[i], pts[i + 1], poly);
    clip_polyline_stationed(pts, stretches, None, None, None).0
}

/// The parts of a NaN-separated polyline that show: `stretches` gives those of the
/// way from the point of a number to the next.
fn clip_polyline_stationed(
    pts: &[[f32; 3]],
    stretches: impl Fn(usize) -> Vec<(f32, f32)>,
    stations: Option<&[f32]>,
    point_segments: Option<&[i32]>,
    taper_widths: Option<&[f32]>,
) -> (Vec<[f32; 3]>, Vec<f32>, Vec<i32>, Vec<f32>) {
    let mut out: Vec<[f32; 3]> = Vec::new();
    let mut out_stations = Vec::new();
    let mut out_segments = Vec::new();
    let mut out_taper_widths = Vec::new();
    let mut i = 0;
    while i < pts.len() {
        if !pts[i][0].is_finite() || !pts[i][1].is_finite() {
            i += 1;
            continue;
        }
        let start = i;
        while i < pts.len() && pts[i][0].is_finite() && pts[i][1].is_finite() {
            i += 1;
        }
        let seg = &pts[start..i];
        let mut last: Option<[f32; 3]> = None;
        for j in 0..seg.len().saturating_sub(1) {
            for (ta, tb) in stretches(start + j) {
                let lerp_point = |t: f32| {
                    [
                        seg[j][0] + (seg[j + 1][0] - seg[j][0]) * t,
                        seg[j][1] + (seg[j + 1][1] - seg[j][1]) * t,
                        seg[j][2] + (seg[j + 1][2] - seg[j][2]) * t,
                    ]
                };
                let a = lerp_point(ta);
                let b = lerp_point(tb);
                let station = |t: f32| {
                    stations.map_or(0.0, |values| {
                        let a = values[start + j];
                        a + (values[start + j + 1] - a) * t
                    })
                };
                let taper_width = |t: f32| {
                    taper_widths.map_or(0.0, |widths| {
                        let w0 = widths[start + j];
                        w0 + (widths[start + j + 1] - w0) * t
                    })
                };
                // The heights are those of the drawing, and only as exact as that.
                let near = [1e-4, 1e-4, 1e-4_f32.max(4.0 * f32::EPSILON * a[2].abs())];
                let contiguous =
                    last.is_some_and(|l| (0..3).all(|axis| (l[axis] - a[axis]).abs() <= near[axis]));
                if !contiguous {
                    if !out.is_empty() {
                        out.push(NAN3);
                        if stations.is_some() {
                            out_stations.push(0.0);
                        }
                        if point_segments.is_some() {
                            out_segments.push(-1);
                        }
                        if taper_widths.is_some() {
                            out_taper_widths.push(0.0);
                        }
                    }
                    out.push(a);
                    if stations.is_some() {
                        out_stations.push(station(ta));
                    }
                    if let Some(segments) = point_segments {
                        out_segments.push(segments[start + j]);
                    }
                    if taper_widths.is_some() {
                        out_taper_widths.push(taper_width(ta));
                    }
                }
                out.push(b);
                if stations.is_some() {
                    out_stations.push(station(tb));
                }
                if let Some(segments) = point_segments {
                    out_segments.push(segments[start + j]);
                }
                if taper_widths.is_some() {
                    out_taper_widths.push(taper_width(tb));
                }
                last = Some(b);
            }
        }
    }
    (out, out_stations, out_segments, out_taper_widths)
}

/// Return the inside-the-polygon sub-segments of `p0`→`p1` as endpoint pairs.
/// Handles convex and concave boundaries by testing the midpoint of every
/// interval between consecutive boundary crossings.
#[cfg(test)]
fn clip_segment(p0: [f32; 3], p1: [f32; 3], poly: &[[f32; 2]]) -> Vec<([f32; 3], [f32; 3])> {
    let lerp = |t: f32| {
        [
            p0[0] + (p1[0] - p0[0]) * t,
            p0[1] + (p1[1] - p0[1]) * t,
            p0[2] + (p1[2] - p0[2]) * t,
        ]
    };
    clip_segment_params(p0, p1, poly)
        .into_iter()
        .map(|(a, b)| (lerp(a), lerp(b)))
        .collect()
}

/// How near to each other points that far out are the same in single precision.
fn nearness<const N: usize>(points: [[f32; 2]; N]) -> f32 {
    1e-6 * points.iter().flatten().fold(0.0, |far: f32, v| far.max(v.abs()))
}

/// Whether a point lies inside a boundary, or on a side of it: a line that shows may end
/// there, or run along it.
fn lies_inside(at: [f32; 2], poly: &[[f32; 2]]) -> bool {
    let mut sides = poly.iter().zip(poly.iter().cycle().skip(1));
    point_in_poly(at[0], at[1], poly) || sides.any(|(a, b)| lies_on_side(at, [*a, *b]))
}

/// Whether a point lies on a side of a boundary, as near as single precision tells.
fn lies_on_side(at: [f32; 2], [a, b]: [[f32; 2]; 2]) -> bool {
    let near = nearness([at, a, b]);
    let [way, from] = [b, at].map(|to| [to[0] - a[0], to[1] - a[1]]);
    let size = way[0].hypot(way[1]);
    let off = (way[0] * from[1] - way[1] * from[0]).abs();
    let share = (way[0] * from[0] + way[1] * from[1]) / (size * size);
    off <= near * size && (0.0..=1.0).contains(&share)
}

/// The stretches of `p0`→`p1` that a boundary lets show: those inside it, and where the
/// segment runs along a side, all of that or nothing.
fn shown_stretches(
    p0: [f32; 3],
    p1: [f32; 3],
    poly: &[[f32; 2]],
    sides_show: bool,
) -> Vec<(f32, f32)> {
    let inside = clip_segment_params(p0, p1, poly);
    let way = [p1[0] - p0[0], p1[1] - p0[1]];
    let length = way[0].hypot(way[1]);
    let from_start = |at: [f32; 2]| [at[0] - p0[0], at[1] - p0[1]];
    let along: Vec<(f32, f32)> = poly
        .iter()
        .zip(poly.iter().cycle().skip(1))
        .filter(|(a, b)| a[0].is_finite() && b[0].is_finite())
        .filter_map(|(&a, &b)| {
            let near = nearness([[p0[0], p0[1]], [p1[0], p1[1]], a, b]);
            if length <= near {
                // Seen as a point.
                return lies_on_side([p0[0], p0[1]], [a, b]).then_some((0.0, 1.0));
            }
            let (a, b) = (from_start(a), from_start(b));
            let off = |at: [f32; 2]| (way[0] * at[1] - way[1] * at[0]).abs();
            if off(a) > near * length || off(b) > near * length {
                return None;
            }
            let share = |at: [f32; 2]| (way[0] * at[0] + way[1] * at[1]) / (length * length);
            let (from, to) = (share(a).min(share(b)).max(0.0), share(a).max(share(b)).min(1.0));
            (from < to).then_some((from, to))
        })
        .collect();
    if along.is_empty() {
        return inside;
    }
    let mut ends: Vec<f32> = inside.iter().chain(&along).flat_map(|part| [part.0, part.1]).collect();
    ends.sort_by(f32::total_cmp);
    let within = |parts: &[(f32, f32)], at: f32| parts.iter().any(|part| part.0 < at && at < part.1);
    let mut shown: Vec<(f32, f32)> = Vec::new();
    for part in ends.windows(2) {
        let middle = 0.5 * (part[0] + part[1]);
        let on_side = within(&along, middle);
        if part[0] >= part[1] || !(if on_side { sides_show } else { within(&inside, middle) }) {
            continue;
        }
        match shown.last_mut() {
            Some(last) if last.1 == part[0] => last.1 = part[1],
            _ => shown.push((part[0], part[1])),
        }
    }
    shown
}

pub(in crate::scene) fn clip_segment_params(p0: [f32; 3], p1: [f32; 3], poly: &[[f32; 2]]) -> Vec<(f32, f32)> {
    let mut ts: Vec<f32> = vec![0.0, 1.0];
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        if let Some(t) = seg_cross_t(p0, p1, poly[j], poly[i]) {
            if t > 0.0 && t < 1.0 {
                ts.push(t);
            }
        }
        j = i;
    }
    ts.sort_by(|a, b| a.total_cmp(b));
    ts.dedup_by(|a, b| (*a - *b).abs() < 1e-7);

    let point = |t: f32| {
        [
            p0[0] + (p1[0] - p0[0]) * t,
            p0[1] + (p1[1] - p0[1]) * t,
            p0[2] + (p1[2] - p0[2]) * t,
        ]
    };
    let mut out = Vec::new();
    for w in ts.windows(2) {
        let mid = point(0.5 * (w[0] + w[1]));
        if point_in_poly(mid[0], mid[1], poly) {
            out.push((w[0], w[1]));
        }
    }
    out
}

/// Parameter `t` along segment `p0`→`p1` where it crosses the boundary edge
/// `a`→`b`, or `None` if they do not cross within the edge's extent.
fn seg_cross_t(p0: [f32; 3], p1: [f32; 3], a: [f32; 2], b: [f32; 2]) -> Option<f32> {
    let r = (p1[0] - p0[0], p1[1] - p0[1]);
    let s = (b[0] - a[0], b[1] - a[1]);
    let denom = r.0 * s.1 - r.1 * s.0;
    if denom.abs() < 1e-12 {
        return None;
    }
    let qp = (a[0] - p0[0], a[1] - p0[1]);
    let t = (qp.0 * s.1 - qp.1 * s.0) / denom;
    let u = (qp.0 * r.1 - qp.1 * r.0) / denom;
    if (0.0..=1.0).contains(&u) {
        Some(t)
    } else {
        None
    }
}

/// Clip a flat triangle list against the convex `pieces` of the boundary
/// (Sutherland–Hodgman per triangle and piece, fan-triangulating each convex result).
fn clip_triangles(tris: &[[f32; 3]], pieces: &[Vec<[f32; 2]>]) -> Vec<[f32; 3]> {
    let mut out = Vec::new();
    for tri in tris.as_chunks::<3>().0 {
        for piece in pieces {
            let clipped = sutherland_hodgman(tri, piece);
            for k in 1..clipped.len().saturating_sub(1) {
                out.push(clipped[0]);
                out.push(clipped[k]);
                out.push(clipped[k + 1]);
            }
        }
    }
    out
}

fn sutherland_hodgman(tri: &[[f32; 3]], poly: &[[f32; 2]]) -> Vec<[f32; 3]> {
    // Boundary orientation decides which half-plane is "inside".
    let mut area2 = 0.0f32;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        area2 += poly[j][0] * poly[i][1] - poly[i][0] * poly[j][1];
        j = i;
    }
    let ccw = area2 > 0.0;

    let mut output: Vec<[f32; 3]> = tri.to_vec();
    let mut j = n - 1;
    for i in 0..n {
        if output.is_empty() {
            break;
        }
        let (a, b) = (poly[j], poly[i]);
        j = i;
        let inside = |p: &[f32; 3]| {
            let cr = (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
            if ccw {
                cr >= 0.0
            } else {
                cr <= 0.0
            }
        };
        let input = std::mem::take(&mut output);
        let len = input.len();
        for k in 0..len {
            let cur = input[k];
            let prev = input[(k + len - 1) % len];
            let cur_in = inside(&cur);
            let prev_in = inside(&prev);
            if cur_in {
                if !prev_in {
                    output.push(line_cross(prev, cur, a, b));
                }
                output.push(cur);
            } else if prev_in {
                output.push(line_cross(prev, cur, a, b));
            }
        }
    }
    output
}

/// Intersection of segment `p0`→`p1` with the infinite line through `a`→`b`,
/// interpolating Z.
fn line_cross(p0: [f32; 3], p1: [f32; 3], a: [f32; 2], b: [f32; 2]) -> [f32; 3] {
    let r = (p1[0] - p0[0], p1[1] - p0[1]);
    let s = (b[0] - a[0], b[1] - a[1]);
    let denom = r.0 * s.1 - r.1 * s.0;
    let t = if denom.abs() < 1e-12 {
        0.0
    } else {
        ((a[0] - p0[0]) * s.1 - (a[1] - p0[1]) * s.0) / denom
    };
    [
        p0[0] + r.0 * t,
        p0[1] + r.1 * t,
        p0[2] + (p1[2] - p0[2]) * t,
    ]
}

fn recompute_aabb(points: &[[f32; 3]], tris: &[[f32; 3]]) -> [f32; 4] {
    let mut bb = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    let mut any = false;
    for p in points.iter().chain(tris.iter()) {
        if p[0].is_finite() && p[1].is_finite() {
            bb[0] = bb[0].min(p[0]);
            bb[1] = bb[1].min(p[1]);
            bb[2] = bb[2].max(p[0]);
            bb[3] = bb[3].max(p[1]);
            any = true;
        }
    }
    if any {
        bb
    } else {
        [0.0; 4]
    }
}

#[cfg(test)]
mod outline_tests;
#[cfg(test)]
mod wide_line_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> Vec<[f32; 2]> {
        vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]
    }

    #[test]
    fn point_in_poly_basic() {
        let p = square();
        assert!(point_in_poly(5.0, 5.0, &p));
        assert!(!point_in_poly(15.0, 5.0, &p));
        assert!(!point_in_poly(-1.0, 5.0, &p));
    }

    #[test]
    fn segment_clipped_to_boundary() {
        // Horizontal line crossing the square from outside to outside.
        let segs = clip_segment([-5.0, 5.0, 0.0], [15.0, 5.0, 0.0], &square());
        assert_eq!(segs.len(), 1);
        let (a, b) = segs[0];
        assert!((a[0] - 0.0).abs() < 1e-3);
        assert!((b[0] - 10.0).abs() < 1e-3);
    }

    /// What runs along a side shows on a rectangle, on all of its sides, and on none of a
    /// polygon's; beside it both show the same.
    #[test]
    fn a_line_along_a_side_shows_on_a_rectangle_alone() {
        let shown = |from: [f32; 2], to: [f32; 2], sides_show: bool| {
            let [from, to] = [from, to].map(|[x, y]| [x, y, 0.0]);
            shown_stretches(from, to, &square(), sides_show)
        };
        let corners = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        for (k, from) in corners.into_iter().enumerate() {
            let to = corners[(k + 1) % 4];
            for (from, to) in [(from, to), (to, from)] {
                assert_eq!(shown(from, to, true), [(0.0, 1.0)], "{from:?} {to:?}");
                assert!(shown(from, to, false).is_empty(), "{from:?} {to:?}");
            }
        }
        // It goes on past the side, stands on it, and lies beside it.
        assert_eq!(shown([-10.0, 10.0], [10.0, 10.0], true), [(0.5, 1.0)]);
        assert!(shown([-10.0, 10.0], [10.0, 10.0], false).is_empty());
        assert_eq!(shown([10.0, 5.0], [10.0, 5.0], true), [(0.0, 1.0)]);
        assert!(shown([10.0, 5.0], [10.0, 5.0], false).is_empty());
        for sides_show in [true, false] {
            assert_eq!(shown([-10.0, 9.9], [10.0, 9.9], sides_show), [(0.5, 1.0)]);
            assert!(shown([-10.0, 10.1], [10.0, 10.1], sides_show).is_empty());
        }
    }

    /// Where a line that shows ends on the boundary, or turns there, it can be snapped to.
    #[test]
    fn the_corners_of_a_frame_along_the_boundary_stay() {
        let corners = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let frame = corners.map(|[x, y]: [f64; 2]| [x, y, 0.0]);
        let mut wire = WireModel::solid_f64("1".into(), frame.to_vec(), [1.0; 4], false);
        wire.key_vertices = [&frame[..], &[[4.0, 10.0, 0.0], [4.0, 10.1, 0.0], [-0.1, 0.0, 0.0]]].concat();
        let mut wires = vec![wire];
        clip_wires(&mut wires, &corners);
        assert_eq!(wires[0].key_vertices, [&frame[..], &[[4.0, 10.0, 0.0]]].concat());
    }

    /// A fill that lies level is cut as exactly by a clip with a depth, at the coordinates
    /// of a survey too.
    #[test]
    fn a_level_fill_is_cut_exactly_far_from_the_origin() {
        use document::entities::{BoundaryEdge, BoundaryPath, Hatch, PolylineEdge};
        use document::types::Vector2;
        let (east, north) = (512_345.0, 4_512_345.0);
        let at = |x: f64, y: f64| Vector2::new(east + x, north + y);
        let corners = vec![at(0.0, 0.0), at(8.0, 0.0), at(8.0, 5.0), at(0.0, 5.0)];
        let mut path = BoundaryPath::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(corners, true)));
        let mut hatch = Hatch::solid();
        hatch.paths.push(path);
        hatch.elevation = 2.0;
        let mut filter = SpatialFilter::new();
        filter.boundary_points = vec![at(1.23, -1.0), at(6.78, 4.56)];
        filter.front_clip = Some(3.0);
        let clip = Clip::of(&filter, &Transform::identity());
        let whole = crate::scene::Scene::hatch_model_from_dxf(&hatch, [1.0; 4]).expect("a fill");
        let mut cut = whole.clone();
        assert!(clip_hatch(&mut cut, &[], &[clip]));
        for (axis, want) in [(0, [1.23, 6.78]), (1, [0.0, 4.56])] {
            let from = cut.world_origin[axis] - [east, north][axis];
            let ends = cut.boundary.iter().map(|at| from + f64::from(at[axis]));
            let ends = ends.fold([f64::MAX, f64::MIN], |[lo, hi], v| [lo.min(v), hi.max(v)]);
            assert!((ends[0] - want[0]).abs() < 1e-4 && (ends[1] - want[1]).abs() < 1e-4, "{ends:?}");
        }
        filter.front_clip = Some(1.0);
        assert!(!clip_hatch(&mut whole.clone(), &[], &[Clip::of(&filter, &Transform::identity())]));
    }

    /// The planes lie at their distances from the boundary, wherever it is kept. A back one
    /// that is not behind the front one, as a file may have it, does not count.
    #[test]
    fn a_clip_reaches_from_its_front_to_its_back_plane() {
        let mut filter = SpatialFilter::new();
        filter.boundary_points = vec![
            document::types::Vector2::new(-1.0, -1.0),
            document::types::Vector2::new(1.0, 1.0),
        ];
        filter.clip_bound_transform = document::types::Matrix4::translation(0.0, 0.0, -100.0);
        for (front, back, want) in [
            (None, None, -9..=9),
            (Some(3.0), None, -9..=3),
            (None, Some(-2.0), -2..=9),
            (Some(3.0), Some(-2.0), -2..=3),
            (Some(-3.0), Some(2.0), -9..=-3),
            (Some(0.0), Some(0.0), -9..=0),
        ] {
            (filter.front_clip, filter.back_clip) = (front, back);
            let clip = Clip::of(&filter, &Transform::identity());
            let reached = |z: &i32| clip.reaches(DVec3::new(0.0, 0.0, 100.0 + f64::from(*z)));
            let reached: Vec<i32> = (-9..=9).filter(reached).collect();
            assert_eq!(reached, want.collect::<Vec<_>>(), "{front:?} {back:?}");
        }
    }

    #[test]
    fn segment_fully_outside_dropped() {
        let segs = clip_segment([20.0, 5.0, 0.0], [30.0, 5.0, 0.0], &square());
        assert!(segs.is_empty());
    }

    #[test]
    fn polyline_keeps_inside_run() {
        // Polyline that dips outside then comes back: expect a NaN break.
        let pts = vec![
            [5.0, 5.0, 0.0],
            [15.0, 5.0, 0.0],
            [15.0, 8.0, 0.0],
            [5.0, 8.0, 0.0],
        ];
        let out = clip_polyline(&pts, &square());
        assert!(out.iter().any(|p| p[0].is_nan()));
        assert!(out.iter().all(|p| p[0].is_nan() || p[0] <= 10.0 + 1e-3));
    }

    #[test]
    fn resolves_filter_and_clips_block_geometry() {
        use document::objects::Dictionary;
        use document::types::Vector2;

        // Handles: insert, xdict, acad_filter dict, spatial filter.
        let (h_ins, h_xdict, h_filter, h_spatial) = (
            Handle::new(0x10),
            Handle::new(0x11),
            Handle::new(0x12),
            Handle::new(0x13),
        );

        let mut doc = Document::new();

        // xdictionary → ACAD_FILTER → SPATIAL chain.
        let mut xdict = Dictionary::new();
        xdict.handle = h_xdict;
        xdict.add_entry("ACAD_FILTER", h_filter);
        doc.objects.insert(h_xdict, ObjectType::Dictionary(xdict));

        let mut filter_dict = Dictionary::new();
        filter_dict.handle = h_filter;
        filter_dict.add_entry("SPATIAL", h_spatial);
        doc.objects
            .insert(h_filter, ObjectType::Dictionary(filter_dict));

        let mut sf = SpatialFilter::new();
        sf.handle = h_spatial;
        sf.display_enabled = true;
        sf.boundary_points = vec![Vector2::new(0.0, 0.0), Vector2::new(10.0, 10.0)];
        doc.objects.insert(h_spatial, ObjectType::SpatialFilter(Box::new(sf)));

        // Identity-transform insert (origin, unit scale, no rotation).
        let mut ins = Insert::new("BLK", Vector3::new(0.0, 0.0, 0.0));
        ins.common.handle = h_ins;
        ins.common.xdictionary_handle = Some(h_xdict);

        let resolved = insert_spatial_filter(&doc, &ins).expect("filter resolves");
        let poly = world_clip_polygon_f64(resolved, &ins);
        assert_eq!(poly.len(), 4);

        // A polyline half inside, half outside the 0..10 square.
        let mut wires = vec![WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: vec![[5.0, 5.0, 0.0], [15.0, 5.0, 0.0]].into(),
                ..Default::default()
            }),
            ..Default::default()
        }];
        clip_wires(&mut wires, &poly);

        assert_eq!(wires.len(), 1);
        let pts = &wires[0].points;
        assert!(pts.iter().all(|p| p[0].is_nan() || p[0] <= 10.0 + 1e-3));
        assert!(pts.iter().any(|p| (p[0] - 10.0).abs() < 1e-3));
    }

    /// The pattern of a fill on a slope stays where it was once its block is cut: in its
    /// own plane, as the screen and a sheet draw it, and laid out on the plan.
    #[test]
    fn a_cut_leaves_the_pattern_of_a_sloping_fill_in_place() {
        use crate::scene::model::hatch_model::HatchModel;
        use document::entities::{BoundaryEdge, BoundaryPath, Hatch, HatchPatternLine, PolylineEdge};
        use document::types::Vector2;
        let corners = [[0.0, 0.0], [20.0, 0.0], [20.0, 12.0], [0.0, 12.0]];
        let corners = corners.map(|[x, y]| Vector2::new(x, y)).to_vec();
        let mut path = BoundaryPath::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(corners, true)));
        let mut hatch = Hatch::new();
        hatch.is_solid = false;
        hatch.paths.push(path);
        hatch.pattern.name = "LINES".into();
        hatch.pattern.lines = vec![HatchPatternLine {
            angle: 0.0,
            base_point: Vector2::new(0.0, 0.3),
            offset: Vector2::new(0.0, 0.7),
            dash_lengths: Vec::new(),
        }];
        let half = 0.5_f64.sqrt();
        hatch.normal = Vector3::new(0.0, -half, half);
        let whole = crate::scene::Scene::hatch_model_from_dxf(&hatch, [1.0; 4]).expect("a fill");
        let mut cut = whole.clone();
        // From above the fill is 8.5 deep.
        let outline = vec![[5.0, 2.0], [15.0, 2.0], [15.0, 7.5], [5.0, 7.5]];
        assert!(clip_hatch(&mut cut, &[Clip::on_plan(&outline)], &[]));
        let lines = |fill: &HatchModel| -> [Vec<f64>; 2] {
            let in_space = fill.pattern_strokes_in_space().iter().map(|[a, _]| a[2]).collect();
            let on_the_plan = fill.pattern_segments_for_plot().iter().map(|[a, _]| a[1]).collect();
            [in_space, on_the_plan]
        };
        for (left, all) in lines(&cut).iter().zip(&lines(&whole)) {
            assert!(left.len() > 3 && left.len() < all.len(), "{left:?} of {all:?}");
            for at in left {
                let stays = all.iter().any(|line| (line - at).abs() < 1e-4);
                assert!(stays, "{at} is no line of {all:?}");
            }
        }
    }

    #[test]
    fn hatch_boundary_clipped_kept_and_dropped() {
        let clip: Vec<[f64; 2]> = square().iter().map(|p| p.map(f64::from)).collect(); // 0..10
                             // Hatch loop straddling the right edge → clipped to x<=10.
        let straddle = [[5.0, 5.0], [15.0, 5.0], [15.0, 8.0], [5.0, 8.0]];
        let out = clip_hatch_boundary(&straddle, [0.0, 0.0], &clip);
        assert!(!out.is_empty());
        assert!(out.iter().all(|p| p[0].is_nan() || p[0] <= 10.0 + 1e-3));

        // Hatch fully inside → unchanged vertex count.
        let inside = [[1.0, 1.0], [4.0, 1.0], [4.0, 4.0], [1.0, 4.0]];
        let out_in = clip_hatch_boundary(&inside, [0.0, 0.0], &clip);
        assert_eq!(out_in.len(), 4);

        // Hatch fully outside → dropped.
        let outside = [[20.0, 20.0], [25.0, 20.0], [25.0, 25.0]];
        let out_out = clip_hatch_boundary(&outside, [0.0, 0.0], &clip);
        assert!(out_out.is_empty());
    }

    #[test]
    fn hatch_boundary_respects_world_origin() {
        // Same geometry as the straddle case but expressed as offsets from a
        // large world_origin — clipping must account for the origin shift.
        let clip = vec![
            [1000.0, 1000.0],
            [1010.0, 1000.0],
            [1010.0, 1010.0],
            [1000.0, 1010.0],
        ];
        let origin = [1000.0, 1000.0];
        let loop_off = [[5.0, 5.0], [15.0, 5.0], [15.0, 8.0], [5.0, 8.0]];
        let out = clip_hatch_boundary(&loop_off, origin, &clip);
        assert!(!out.is_empty());
        // Offsets must stay <= 10 (i.e. world x <= 1010).
        assert!(out.iter().all(|p| p[0].is_nan() || p[0] <= 10.0 + 1e-3));
    }

    #[test]
    fn hatch_boundary_clip_keeps_its_precision_at_utm() {
        // A 0.2-unit clip at a UTM northing, where an absolute f32 steps by 0.5.
        let origin = [292884.0, 4718791.0];
        let clip = vec![
            [292884.1, 4718791.1],
            [292884.3, 4718791.1],
            [292884.3, 4718791.3],
            [292884.1, 4718791.3],
        ];
        let hatch = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let out = clip_hatch_boundary(&hatch, origin, &clip);
        assert_eq!(out.len(), 4);
        for p in out {
            assert!((0.1 - 1e-4..=0.3 + 1e-4).contains(&p[0]), "{p:?}");
            assert!((0.1 - 1e-4..=0.3 + 1e-4).contains(&p[1]), "{p:?}");
        }
    }

    #[test]
    fn world_polygon_applies_inverse_block_then_insert() {
        use document::types::{Matrix4, Vector2};
        // Clip stored against a normalized space: inverse_block_transform scales
        // the small boundary points up by 1000 into block space, then the insert
        // (scale 0.1 + translation) maps them to world.
        let mut sf = SpatialFilter::new();
        sf.boundary_points = vec![Vector2::new(580.0, 4528.0), Vector2::new(581.0, 4529.0)];
        sf.inverse_block_transform = Matrix4 {
            m: [
                [1000.0, 0.0, 0.0, 0.0],
                [0.0, 1000.0, 0.0, 0.0],
                [0.0, 0.0, 1000.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        };
        let mut ins = Insert::new("BLK", Vector3::new(581668.0, 4064155.0, 0.0));
        ins.set_x_scale(0.1);
        ins.set_y_scale(0.1);

        let poly = world_clip_polygon_f64(&sf, &ins);
        // vert (580,4528) → ×1000 → (580000,4528000) → ×0.1 + insert →
        // (639668, 4516955).
        let xs: Vec<f64> = poly.iter().map(|p| p[0]).collect();
        let ys: Vec<f64> = poly.iter().map(|p| p[1]).collect();
        let minx = xs.iter().cloned().fold(f64::MAX, f64::min);
        let miny = ys.iter().cloned().fold(f64::MAX, f64::min);
        assert!((minx - 639668.0).abs() < 1.0, "minx={minx}");
        assert!((miny - 4516955.0).abs() < 1.0, "miny={miny}");
    }

    #[test]
    fn triangle_clipped_to_square() {
        // Triangle straddling the right edge → clipped, area reduced.
        let tri = [[5.0, 5.0, 0.0], [15.0, 5.0, 0.0], [5.0, 9.0, 0.0]];
        let out = clip_triangles(&tri, &convex_pieces(&square()));
        assert!(!out.is_empty());
        assert!(out.iter().all(|p| p[0] <= 10.0 + 1e-3));
    }

    #[test]
    fn polyline_clip_preserves_interpolated_taper_widths() {
        let mut wires = vec![WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: vec![[0.0, 5.0, 0.0], [20.0, 5.0, 0.0]].into(),
                extras: crate::display::wire_model::WireExtras {
                    taper_widths: vec![2.0, 6.0],
                    ..Default::default()
                }
                .into_optional(),
                ..Default::default()
            }),
            ..Default::default()
        }];
        let poly: Vec<[f64; 2]> = square()
            .into_iter()
            .map(|[x, y]| [f64::from(x), f64::from(y)])
            .collect();
        clip_wires(&mut wires, &poly);
        assert_eq!(wires.len(), 1);
        assert_eq!(wires[0].points.len(), 2);
        assert_eq!(wires[0].taper_widths.len(), wires[0].points.len());
        assert!((wires[0].taper_widths[0] - 2.0).abs() < 1e-4);
        assert!((wires[0].taper_widths[1] - 4.0).abs() < 1e-4);
    }

    /// A coarse circle wire, as the display set keeps it.
    pub(super) fn circle_wire(center: [f64; 2], radius: f64) -> WireModel {
        let points: Vec<[f32; 3]> = (0..=16)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / 16.0;
                [
                    (center[0] + radius * a.cos()) as f32,
                    (center[1] + radius * a.sin()) as f32,
                    0.0,
                ]
            })
            .collect();
        let mut wire = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: points.into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        wire.set_tangent_geoms(vec![crate::display::wire_model::TangentGeom::Circle {
            center: [center[0] as f32, center[1] as f32, 0.0],
            radius: radius as f32,
        }]);
        wire
    }

    #[test]
    fn a_short_clipped_stroke_releases_discarded_snap_storage() {
        let mut wire = WireModel::solid_f64(
            "1".into(),
            vec![[-2., 1., 0.], [1024., 1., 0.]],
            [1.; 4],
            false,
        );
        wire.key_vertices = (0..1024).map(|i| [i as f64 + 0.5, 1., 0.]).collect();
        let mut wires = vec![wire];
        clip_wires(&mut wires, &[[0., 0.], [2., 0.], [2., 2.], [0., 2.]]);
        assert_eq!(wires[0].key_vertices, [[0.5, 1., 0.], [1.5, 1., 0.]]);
        assert!(wires[0].key_vertices.capacity() < 128);
    }

    #[test]
    fn outside_test_includes_curves_and_high_precision_points() {
        let x = 6_000_000.;
        let poly = [[x, 0.], [x + 1., 0.], [x + 1., 1.], [x, 1.]];
        let (clip, bounds) = (Clip::on_plan(&poly), ClipBounds::new(&poly));
        let position = |wire: &WireModel| wire_position(wire, &clip, bounds.as_ref());
        let line = |a, b| {
            WireModel::solid_f64(
                "1".into(),
                vec![[x + a, 0.5, 0.], [x + b, 0.5, 0.]],
                [1.; 4],
                false,
            )
        };
        assert!(matches!(position(&line(1.05, 2.)), ClipPosition::Outside));
        assert!(matches!(position(&line(0.95, 2.)), ClipPosition::Cut));
        assert!(matches!(position(&line(1., 2.)), ClipPosition::Cut));
        let mut stroke = line(2., 4.);
        stroke.world_width = 3.;
        assert!(!matches!(position(&stroke), ClipPosition::Outside));

        // A coarse run alone misses the clip, but its arc can enter it.
        let mut arc = WireModel::solid_f64(
            "2".into(),
            vec![[x + 2., 2., 0.], [x + 2., -1., 0.]],
            [1.; 4],
            false,
        );
        arc.set_tangent_geoms(vec![crate::display::wire_model::TangentGeom::Arc {
            center: [x + 2., 0.5, 0.],
            axis_x: [1., 0., 0.],
            axis_y: [0., 1., 0.],
            radius: 1.5,
            start_angle: std::f64::consts::FRAC_PI_2,
            end_angle: 3. * std::f64::consts::FRAC_PI_2,
        }]);
        assert!(!matches!(position(&arc), ClipPosition::Outside));
        let mut wires = vec![arc, line(1.05, 2.), line(0.95, 2.)];
        clip_wires(&mut wires, &poly);
        assert_eq!(wires.len(), 2);
        assert!(wires[0].points.len() > 2);
    }

    #[test]
    fn large_clips_match_serial_order_points_and_snaps_across_batches() {
        use crate::scene::model::instance_model::{prototype_aabb, stub_wire};
        use std::sync::Arc;

        let x = 6_000_000.125;
        let poly = [[x, 0.], [x + 10., 0.], [x + 10., 10.], [x, 10.]];
        let mut line = WireModel::solid_f64(
            "1".into(),
            vec![[-2., 4., 0.], [12., 4., 0.]],
            [1.; 4],
            false,
        );
        line.key_vertices = vec![[-2., 4., 0.], [3., 4., 0.]];
        let prototype = Arc::new(vec![line, circle_wire([5., 5.], 2.)]);
        let nested = Arc::new(vec![stub_wire(
            Arc::clone(&prototype),
            prototype_aabb(&prototype),
            [0.; 3],
            0.1,
        )]);
        let outside = WireModel::solid("0".into(), vec![[0.; 3], [1.; 3]], [1.; 4], false);
        for copies in [false, true] {
            let mut input = vec![outside.clone(); 8195];
            for i in [0, 511, 512, 1024, 8194] {
                let mut wire = if copies {
                    stub_wire(
                        Arc::clone(&nested),
                        prototype_aabb(&nested),
                        [x, 0., 0.],
                        0.2,
                    )
                } else {
                    WireModel::solid_f64(
                        i.to_string(),
                        vec![[x - 1., 4., 0.], [x + 11., 4., 0.]],
                        [1.; 4],
                        false,
                    )
                };
                wire.name = i.to_string().into();
                wire.selected = i == 512;
                input[i] = wire;
            }
            let mut expected = input.clone();
            clip_serial(&mut expected, &Clip::on_plan(&poly));
            clip_wires(&mut input, &poly);
            assert_eq!(input.len(), if copies { 10 } else { 5 });
            assert_eq!(input.len(), expected.len());
            for (actual, reference) in input.iter().zip(&expected) {
                assert!(actual.stub().is_none());
                assert_eq!(actual.name, reference.name);
                assert_eq!(actual.selected, reference.selected);
                assert_eq!(actual.key_vertices, reference.key_vertices);
                assert_eq!(actual.aabb, reference.aabb);
                assert_eq!(actual.points.len(), reference.points.len());
                for (i, point) in actual.points.iter().enumerate() {
                    assert_eq!(
                        point.map(f32::to_bits),
                        reference.points[i].map(f32::to_bits)
                    );
                    assert_eq!(actual.points_low.get(i), reference.points_low.get(i));
                }
            }
        }
    }

    #[test]
    fn a_circle_the_boundary_does_not_touch_stays_a_circle() {
        let poly: Vec<[f64; 2]> = square().iter().map(|p| p.map(f64::from)).collect();
        let mut wires = vec![circle_wire([5.0, 5.0], 3.0), circle_wire([30.0, 5.0], 3.0)];
        clip_wires(&mut wires, &poly);
        assert_eq!(wires.len(), 1, "the circle outside is gone");
        assert_eq!(wires[0].tangent_geoms.len(), 1);
        assert_eq!(wires[0].points.len(), 17);
    }

    #[test]
    fn a_circle_cut_by_the_boundary_stays_round() {
        let poly: Vec<[f64; 2]> = square().iter().map(|p| p.map(f64::from)).collect();
        let mut wires = vec![circle_wire([10.0, 5.0], 3.0)];
        clip_wires(&mut wires, &poly);
        let points = &wires[0].points;
        assert!(points.iter().all(|p| p[0].is_nan() || p[0] <= 10.0 + 1e-3));
        for (a, b) in points.iter().zip(points.iter().skip(1)) {
            let mid = [(a[0] + b[0]) * 0.5 - 10.0, (a[1] + b[1]) * 0.5 - 5.0];
            let off = 3.0 - mid[0].hypot(mid[1]);
            // A break between runs is NaN, which compares as neither: it passes.
            let outside = off.abs().partial_cmp(&1e-3) == Some(std::cmp::Ordering::Greater);
            assert!(!outside, "a chord lies {off} inside the circle");
        }
    }
}
