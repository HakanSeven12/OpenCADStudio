//! The faces a shaded view fills, in the order to paint them.
//!
//! A page has no depth: what is painted later covers what was painted before. So the
//! faces go from the farthest to the nearest, each after those it covers. Faces that go
//! through each other have no such order, nor have some that lie around each other. There
//! the part that an earlier one hides is taken out of the later one.
//!
//! Those that are seen through come after all the others, without what these hide of them.

use super::numbered_boxes::{nothing, NumberedBoxes, Reach};
use super::*;

/// A face to paint.
#[derive(Clone, Copy, Debug)]
pub(super) struct Paint {
    pub corners: [DVec3; 3],
    /// Faces of one look that follow each other in one plane are painted as one.
    pub look: usize,
    /// Nothing shows through it.
    pub opaque: bool,
}

/// What to fill with a look.
#[derive(Clone, Debug)]
pub(super) struct Painted {
    pub look: usize,
    /// The way it faces, towards the eye.
    pub normal: DVec3,
    /// Three corners a triangle, all anticlockwise as they are seen.
    pub corners: Vec<DVec3>,
}

/// How far something reaches on the page: to the right, up, towards the eye, and across
/// the three ways that the edges go the most. Bars side by side that lie aslant are only
/// told apart by those.
type Around = Reach<6>;
type Boxes = NumberedBoxes<6>;
const TOWARDS_THE_EYE: usize = 2;

/// Faces of one look in one plane.
struct Piece {
    flat: Flat,
    faces: Vec<usize>,
    opaque: bool,
    around: Around,
}

impl Piece {
    /// How near the eye its middle is.
    fn depth(&self) -> f64 {
        (self.around[0][TOWARDS_THE_EYE] + self.around[1][TOWARDS_THE_EYE]) * 0.5
    }
}

struct Painting {
    /// Their corners anticlockwise as they are seen.
    faces: Vec<Paint>,
    /// Where they show.
    placed: Vec<[DVec3; 3]>,
    pieces: Vec<Piece>,
    /// The piece a face is part of. One seen on edge is of none.
    piece_of: Vec<Option<usize>>,
    /// Across the ways that the edges go the most.
    across: [DVec2; 3],
    hiding: Hiding,
}

/// Whether a piece is still to be painted, as numbers of its boxes.
const LEFT: u32 = 0;
const BEGUN: u32 = 1;

/// What of `faces` to paint, from the first to the last.
pub(super) fn painted(sight: Sight, faces: Vec<Paint>) -> Vec<Painted> {
    use crate::par::prelude::*;
    let Some(painting) = Painting::new(sight, faces) else {
        return Vec::new();
    };
    let covers = painting.hiding.covers.iter();
    let boxes: Vec<Around> = covers
        .map(|cover| box_around(&cover.corners, &painting.across))
        .collect();
    let mut boxes = NumberedBoxes::new(&boxes);
    let order = painting.order(&mut boxes);
    let mut rank = vec![0; order.len()];
    for (at, piece) in order.iter().enumerate() {
        rank[*piece] = at as u32;
    }
    // Only what nothing shows through hides something.
    boxes.number(|cover| match painting.piece(cover) {
        Some(piece) if painting.pieces[piece].opaque => rank[piece],
        _ => u32::MAX,
    });
    let mut painted: Vec<Painted> = order
        .into_par_iter()
        .map(|piece| painting.left_of(piece, rank[piece], &boxes))
        .collect();
    painted.retain(|painted| !painted.corners.is_empty());
    painted
}

fn box_around(points: &[DVec3], across: &[DVec2; 3]) -> Around {
    let mut around = nothing();
    for point in points {
        let [a, b, c] = across.map(|way| way.dot(point.truncate()));
        for (way, at) in [point.x, point.y, point.z, a, b, c].into_iter().enumerate() {
            around[0][way] = around[0][way].min(at);
            around[1][way] = around[1][way].max(at);
        }
    }
    around
}

/// Whether two boxes share something of the page.
fn share_the_page(a: &Around, b: &Around) -> bool {
    let overlap = |way: usize| a[0][way] <= b[1][way] && b[0][way] <= a[1][way];
    (0..6).all(|way| way == TOWARDS_THE_EYE || overlap(way))
}

/// Across the three ways that the edges of `faces` go the most, by their lengths.
fn across_the_edges(faces: &[[DVec3; 3]]) -> [DVec2; 3] {
    // Those that go the same way within a degree add up.
    let mut ways = [DVec2::ZERO; 180];
    for face in faces {
        for i in 0..3 {
            let edge = (face[(i + 1) % 3] - face[i]).truncate();
            let edge = if edge.y < 0.0 || (edge.y == 0.0 && edge.x < 0.0) { -edge } else { edge };
            ways[edge.to_angle().to_degrees() as usize % 180] += edge;
        }
    }
    std::array::from_fn(|_| {
        let length = |degree: &usize| ways[*degree].length_squared();
        let most = (0..180).max_by(|a, b| length(a).total_cmp(&length(b))).unwrap_or(0);
        let way = ways[most].normalize_or(DVec2::X);
        // The next one is another.
        (most + 177..most + 184).for_each(|near| ways[near % 180] = DVec2::ZERO);
        way.perp()
    })
}

/// Whether one of two triangles lies beyond a side of the other, both anticlockwise.
fn lie_apart(a: &[DVec3; 3], b: &[DVec3; 3]) -> bool {
    [(a, b), (b, a)].into_iter().any(|(face, other)| {
        (0..3).any(|i| {
            let from = face[i].truncate();
            let side = face[(i + 1) % 3].truncate() - from;
            other.iter().all(|at| side.perp_dot(at.truncate() - from) <= 0.0)
        })
    })
}

impl Painting {
    fn new(sight: Sight, mut faces: Vec<Paint>) -> Option<Self> {
        faces.retain(|face| face.corners.iter().all(|corner| corner.is_finite()));
        if sight.eye.is_some() {
            faces = faces
                .into_iter()
                .flat_map(|face| {
                    let left = sight.before_the_eye(face.corners.to_vec());
                    let left = left.as_chunks::<3>().0.to_vec();
                    left.into_iter()
                        .map(move |corners| Paint { corners, ..face })
                })
                .collect();
        }
        let mut placed = Vec::with_capacity(faces.len());
        for face in &mut faces {
            let mut seen = face.corners.map(|corner| sight.place(corner));
            let [a, b, c] = seen.map(DVec3::truncate);
            if (b - a).perp_dot(c - a) < 0.0 {
                seen.swap(1, 2);
                face.corners.swap(1, 2);
            }
            placed.push(seen);
        }
        let covers: Vec<Face> = faces
            .iter()
            .map(|face| Face {
                corners: face.corners,
                stray: 0.0,
                loose: false,
            })
            .collect();
        let mut hiding = Hiding::of(sight, &covers)?;
        // Of two faces with nothing between them that shows, the nearer is still the one
        // to see.
        for cover in &mut hiding.covers {
            (cover.slack, cover.slack_for_drawn) = (hiding.fine, hiding.fine);
        }
        let across = across_the_edges(&placed);
        let mut pieces = Vec::new();
        let mut piece_of = vec![None; faces.len()];
        let mut first = 0;
        for run in faces.chunk_by(|a, b| a.look == b.look) {
            let corners = placed[first..first + run.len()].iter().copied();
            for (flat, members) in hiding.by_plane(corners) {
                let faces: Vec<usize> = members.into_iter().map(|face| first + face).collect();
                let corners: Vec<DVec3> = faces.iter().flat_map(|face| placed[*face]).collect();
                for face in &faces {
                    piece_of[*face] = Some(pieces.len());
                }
                pieces.push(Piece {
                    flat,
                    faces,
                    opaque: run[0].opaque,
                    around: box_around(&corners, &across),
                });
            }
            first += run.len();
        }
        Some(Self {
            faces,
            placed,
            pieces,
            piece_of,
            across,
            hiding,
        })
    }

    /// The piece that a cover is part of.
    fn piece(&self, cover: usize) -> Option<usize> {
        self.piece_of[self.hiding.covers[cover].of]
    }

    /// The pieces from the farthest to the nearest, each after those it covers, and those
    /// seen through after all the others. Where they go round in a circle one comes too
    /// early. `boxes` are those of the covers.
    fn order(&self, boxes: &mut Boxes) -> Vec<usize> {
        let mut covers = vec![Vec::new(); self.pieces.len()];
        for cover in 0..self.hiding.covers.len() {
            if let Some(piece) = self.piece(cover) {
                covers[piece].push(cover);
            }
        }
        let mut by_depth: Vec<usize> = (0..self.pieces.len()).collect();
        by_depth.sort_by(|a, b| {
            let depth = |piece: &usize| self.pieces[*piece].depth();
            depth(a).total_cmp(&depth(b))
        });
        let mut begun = vec![false; self.pieces.len()];
        let mut order = Vec::with_capacity(self.pieces.len());
        for opaque in [true, false] {
            boxes.number(|cover| match self.piece(cover) {
                Some(piece) if self.pieces[piece].opaque == opaque => LEFT,
                _ => BEGUN,
            });
            let mut begin = |piece: usize, boxes: &mut Boxes| {
                let first = !std::mem::replace(&mut begun[piece], true);
                if first {
                    (covers[piece].iter()).for_each(|cover| boxes.renumber(*cover, BEGUN));
                }
                first
            };
            for &piece in &by_depth {
                if self.pieces[piece].opaque != opaque || !begin(piece, boxes) {
                    continue;
                }
                // Each with the pieces that come before it.
                let mut open = vec![(piece, self.covered_by(piece, boxes))];
                while let Some((piece, covered)) = open.last_mut() {
                    match covered.pop() {
                        Some(next) => {
                            if begin(next, boxes) {
                                open.push((next, self.covered_by(next, boxes)));
                            }
                        }
                        None => {
                            order.push(*piece);
                            open.pop();
                        }
                    }
                }
            }
        }
        order
    }

    /// The pieces left that a piece covers something of, the farthest last.
    fn covered_by(&self, piece: usize, boxes: &Boxes) -> Vec<usize> {
        let mut covered = Vec::new();
        for face in &self.pieces[piece].faces {
            let corners = &self.placed[*face];
            let around = box_around(corners, &self.across);
            let meets = |other: &Around| {
                other[0][TOWARDS_THE_EYE] < around[1][TOWARDS_THE_EYE]
                    && share_the_page(other, &around)
            };
            boxes.search(BEGUN, meets, |cover| {
                if self.covers(corners, &self.pieces[piece].flat, &self.hiding.covers[cover]) {
                    covered.extend(self.piece(cover));
                }
            });
        }
        let depth = |piece: &usize| self.pieces[*piece].depth();
        covered.sort_by(|a, b| depth(b).total_cmp(&depth(a)).then(a.cmp(b)));
        covered.dedup();
        covered
    }

    /// Whether a face lies before another where both show. Of two that go through each
    /// other it is the one that stands out the most.
    fn covers(&self, face: &[DVec3; 3], flat: &Flat, other: &Cover) -> bool {
        if lie_apart(face, &other.corners) {
            return false;
        }
        let mut shared = other.corners.to_vec();
        for i in 0..3 {
            let from = face[i].truncate();
            let side = face[(i + 1) % 3].truncate() - from;
            shared = part_above_zero(&shared, |at| side.perp_dot(at.truncate() - from));
        }
        let (least, most) = shared
            .iter()
            .map(|at| flat.depth_at(at.truncate()) - at.z)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(least, most), depth| {
                (least.min(depth), most.max(depth))
            });
        let ring: Ring = shared.iter().map(|at| at.truncate().to_array()).collect();
        most > other.slack.max(-least) && self.hiding.shows(&ring)
    }

    /// A piece without what those painted before it hide of it. `boxes` have the place of
    /// each in the order as their number, `rank` for this one.
    fn left_of(&self, piece: usize, rank: u32, boxes: &Boxes) -> Painted {
        let Piece {
            flat,
            faces,
            around,
            ..
        } = &self.pieces[piece];
        let sight = &self.hiding.sight;
        let first = &self.faces[faces[0]];
        let [a, b, c] = first.corners;
        let [lo, hi] = around.map(|corner| DVec2::new(corner[0], corner[1]));
        let mut hidden = Vec::new();
        let meets = |other: &Around| {
            other[1][TOWARDS_THE_EYE] > around[0][TOWARDS_THE_EYE] && share_the_page(other, around)
        };
        boxes.search(rank, meets, |cover| {
            let cover = &self.hiding.covers[cover];
            hidden.extend(cover.before(flat, lo, hi, self.hiding.fine));
        });
        let rings: Vec<Ring> = faces
            .iter()
            .map(|face| anticlockwise(&self.placed[*face]))
            .collect();
        let corners = match self.hiding.cut_by(&rings, &hidden) {
            None => faces
                .iter()
                .flat_map(|face| self.faces[*face].corners)
                .collect(),
            Some(left) => filled(&left)
                .iter()
                .map(|at| sight.point_at(flat.point_at(*at)))
                .collect(),
        };
        Painted {
            look: first.look,
            normal: (b - a).cross(c - a).normalize_or_zero(),
            corners,
        }
    }
}

#[cfg(test)]
mod tests;
