//! What the clipped blocks a picture is in leave of it. Their outlines are closed
//! rings on the ground plane that cut straight down, as they cut the lines and
//! the fills of the block. Those of a block that stands upright or on a slope cut
//! the way they look.

use super::image_model::{ImageModel, ImageQuadVertex};
use crate::scene::pick::xclip::{box_lies_inside, Clip};
use crate::scene::{split_f64, split_sum};
use glam::{DVec2, DVec3};

impl ImageModel {
    fn corner(&self, k: usize) -> DVec3 {
        split_sum(self.corners[k], self.corners_low[k]).into()
    }

    /// The outlines among `clips` that cut this picture. One that holds it all
    /// does not, so the copies of its block still share what they draw. That of
    /// a block that stands upright is a line from above, with nothing inside: it
    /// would take the whole picture away, so the picture keeps it all.
    pub(in crate::scene) fn cuts_among(&self, clips: &[Vec<[f64; 2]>]) -> Vec<Vec<[f64; 2]>> {
        let corners = [0, 1, 2, 3].map(|k| self.corner(k).truncate());
        let low = corners.into_iter().fold(DVec2::MAX, DVec2::min).to_array();
        let high = corners.into_iter().fold(DVec2::MIN, DVec2::max).to_array();
        let cuts = |ring: &&Vec<[f64; 2]>| has_width(ring) && !box_lies_inside(low, high, ring);
        clips.iter().filter(cuts).cloned().collect()
    }

    /// Those of `clips`, which do not look straight down, that cut this picture.
    pub(in crate::scene) fn turned_cuts_among(&self, clips: &[Clip]) -> Vec<Clip> {
        let corners = [0, 1, 2, 3].map(|k| self.corner(k));
        clips.iter().filter(|clip| !clip.holds(corners)).cloned().collect()
    }

    /// Whether a clipped block it is in cuts it.
    pub(in crate::scene) fn is_cut(&self) -> bool {
        !self.cuts.is_empty() || !self.turned_cuts.is_empty()
    }

    /// Its triangles, less what `cuts` and `turned_cuts` take away.
    pub(in crate::scene) fn shown_triangles(&self) -> Vec<ImageQuadVertex> {
        let mut shown = self.verts.clone();
        for outline in &self.cuts {
            shown = inside_outline(&shown, outline, DVec3::truncate);
        }
        for clip in &self.turned_cuts {
            shown = inside_outline(&shown, clip.outline(), |at| clip.place(at).truncate());
        }
        shown
    }

    /// `outline` where it meets the plane of the picture. `None` for a picture
    /// that stands upright, which it meets along lines.
    pub(in crate::scene) fn outline_on_plane(&self, outline: &[[f64; 2]]) -> Option<Vec<[f64; 3]>> {
        let from = self.corner(0);
        let normal = (self.corner(1) - from).cross(self.corner(3) - from);
        if normal.z.abs() <= normal.length() * 1e-9 {
            return None;
        }
        let slope = -normal.truncate() / normal.z;
        let place = |&[x, y]: &[f64; 2]| {
            let height = from.z + slope.dot(DVec2::new(x, y) - from.truncate());
            [x, y, height]
        };
        Some(outline.iter().map(place).collect())
    }

    /// Takes away what is outside `outline`.
    pub(in crate::scene) fn cut_by(&mut self, outline: &[[f64; 2]]) {
        self.verts = inside_outline(&self.verts, outline, DVec3::truncate);
    }

    /// Takes away what `clip` does not let show; `false` when that is all of it.
    pub(in crate::scene) fn cut_by_clip(&mut self, clip: &Clip) -> bool {
        self.verts = inside_outline(&self.verts, clip.outline(), |at| clip.place(at).truncate());
        !self.verts.is_empty()
    }
}

/// Whether the points of `ring` do not lie in one line.
fn has_width(ring: &[[f64; 2]]) -> bool {
    let Some(&from) = ring.first() else {
        return false;
    };
    let offsets = || {
        ring.iter()
            .map(|point| DVec2::from(*point) - DVec2::from(from))
    };
    let along = offsets().max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
    along.is_some_and(|along| {
        let least = along.length_squared() * 1e-6;
        offsets().any(|offset| along.perp_dot(offset).abs() > least)
    })
}

/// The part of `triangles` inside `outline`, among whose points `seen` puts those of
/// the drawing. By the even-odd rule: the outline of a block with a part cut out of it
/// goes around that part too.
fn inside_outline(
    triangles: &[ImageQuadVertex],
    outline: &[[f64; 2]],
    seen: impl Fn(DVec3) -> DVec2,
) -> Vec<ImageQuadVertex> {
    let mut inside = Vec::new();
    let Some(&[x0, y0]) = outline.first() else {
        return inside;
    };
    // Positive on the left of the way from `a` to `b`.
    let left = |a: [f64; 2], b: [f64; 2], p: [f64; 2]| {
        (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
    };
    let ring = outline.iter().map(|&[x, y]| [x - x0, y - y0]).collect();
    let (points, pieces) = ocs_geom::geom2d::triangulate_rings(&[ring]);
    let pieces: Vec<[[f64; 2]; 3]> = pieces
        .into_iter()
        .map(|piece| piece.map(|index| points[index]))
        .collect();
    let place = |vertex: &ImageQuadVertex| {
        let at = seen(split_sum(vertex.pos, vertex.pos_low).into());
        [at.x - x0, at.y - y0]
    };
    let apart = |a: &[[f64; 2]; 3], b: &[[f64; 2]; 3]| {
        (0..2).any(|axis| {
            let low = |of: &[[f64; 2]; 3]| of.iter().fold(f64::MAX, |v, p| v.min(p[axis]));
            let high = |of: &[[f64; 2]; 3]| of.iter().fold(f64::MIN, |v, p| v.max(p[axis]));
            high(a) < low(b) || high(b) < low(a)
        })
    };
    for triangle in triangles.chunks_exact(3) {
        let covered = [0, 1, 2].map(|k| place(&triangle[k]));
        for piece in pieces.iter().filter(|piece| !apart(piece, &covered)) {
            let [a, b, c] = *piece;
            let turn = left(a, b, c).signum();
            let mut polygon = triangle.to_vec();
            for (from, to) in [(a, b), (b, c), (c, a)] {
                polygon = keep_side(&polygon, |vertex| left(from, to, place(vertex)) * turn);
            }
            push_fan(&polygon, &mut inside);
        }
    }
    inside
}

/// The part of a convex polygon where `side`, linear over it, is not negative.
pub(in crate::scene) fn keep_side(
    polygon: &[ImageQuadVertex],
    side: impl Fn(&ImageQuadVertex) -> f64,
) -> Vec<ImageQuadVertex> {
    let mut kept = Vec::with_capacity(polygon.len() + 1);
    let Some(mut from) = polygon.last() else {
        return kept;
    };
    for to in polygon {
        let (start, end) = (side(from), side(to));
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

/// The point of an edge at the share `t` of its way. In double precision: far
/// from the origin, as at the coordinates of a survey, the high part of a
/// position alone is half a metre coarse.
fn between(start: &ImageQuadVertex, end: &ImageQuadVertex, t: f64) -> ImageQuadVertex {
    let at = |start: f64, end: f64| start + (end - start) * t;
    let from = split_sum(start.pos, start.pos_low);
    let to = split_sum(end.pos, end.pos_low);
    let (pos, pos_low) = split_f64([0, 1, 2].map(|i| at(from[i], to[i])));
    let uv = [0, 1].map(|i| at(f64::from(start.uv[i]), f64::from(end.uv[i])) as f32);
    ImageQuadVertex { pos, uv, pos_low }
}

/// A convex polygon as triangles.
pub(in crate::scene) fn push_fan(
    polygon: &[ImageQuadVertex],
    triangles: &mut Vec<ImageQuadVertex>,
) {
    for index in 1..polygon.len().saturating_sub(1) {
        triangles.extend([polygon[0], polygon[index], polygon[index + 1]]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a survey puts the corner of a picture.
    const E: f64 = 500_000.0;
    const N: f64 = 6_900_000.0;

    /// A picture of 100 by 100 at the coordinates of a survey.
    fn picture() -> ImageModel {
        let rect = [E, N, E + 100.0, N + 100.0];
        ImageModel::from_rgba_rect(vec![255; 4], 1, 1, rect).expect("a picture")
    }

    fn ring(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
        points.iter().map(|&[x, y]| [E + x, N + y]).collect()
    }

    fn square(low: f64, high: f64) -> Vec<[f64; 2]> {
        ring(&[[low, low], [high, low], [high, high], [low, high]])
    }

    /// The outline of a block with a part cut out: around the block and then
    /// around the part.
    fn with_a_part_cut_out() -> Vec<[f64; 2]> {
        ring(&[
            [0.0, 0.0],
            [50.0, 0.0],
            [50.0, 100.0],
            [0.0, 100.0],
            [0.0, 0.0],
            [10.0, 10.0],
            [10.0, 30.0],
            [30.0, 30.0],
            [30.0, 10.0],
            [10.0, 10.0],
        ])
    }

    /// What is inside every outline shows, and every point of it keeps its
    /// pixel.
    #[test]
    fn outlines_cut_a_picture_and_leave_its_pixels_in_place() {
        let mut model = picture();
        let half = ring(&[[-9.0, -9.0], [90.0, -9.0], [90.0, 50.0], [-9.0, 50.0]]);
        model.cuts = model.cuts_among(&[with_a_part_cut_out(), half]);
        assert_eq!(model.cuts.len(), 2);
        let shown = model.shown_triangles();
        let place = |vertex: &ImageQuadVertex| {
            let [x, y, _] = split_sum(vertex.pos, vertex.pos_low);
            [x - E, y - N]
        };
        let area: f64 = shown
            .chunks_exact(3)
            .map(|triangle| {
                let [a, b, c] = [0, 1, 2].map(|k| DVec2::from(place(&triangle[k])));
                (b - a).perp_dot(c - a).abs() / 2.0
            })
            .sum();
        assert!(
            (area - 2100.0).abs() < 0.01,
            "50 by 50 less 20 by 20, {area}"
        );
        for vertex in &shown {
            let [x, y] = place(vertex);
            let pixel = [x / 100.0, 1.0 - y / 100.0];
            for k in 0..2 {
                let found = f64::from(vertex.uv[k]);
                assert!((found - pixel[k]).abs() < 1e-6, "{vertex:?} at {pixel:?}");
            }
        }
    }

    /// Only what cuts the picture counts: not an outline around all of it, and
    /// not one that is a line from above, as that of a block that stands upright.
    #[test]
    fn an_outline_that_does_not_cut_leaves_the_picture_as_it_is() {
        let model = picture();
        let upright = ring(&[[5.0, 2.0], [15.0, 7.0], [15.0, 7.0], [5.0, 2.0]]);
        let around = square(-5.0, 105.0);
        assert!(model.cuts_among(&[upright, around]).is_empty());
        let beside = square(200.0, 300.0);
        let bow_tie = ring(&[[0.0, 0.0], [10.0, 10.0], [10.0, 0.0], [0.0, 10.0]]);
        let cuts = [square(5.0, 95.0), with_a_part_cut_out(), beside, bow_tie];
        assert_eq!(model.cuts_among(&cuts), cuts);
    }

    /// The boundary of a block that stands upright cuts the way it looks, and every
    /// point of what is left keeps its pixel.
    #[test]
    fn the_boundary_of_an_upright_block_cuts_an_upright_picture() {
        use document::types::{Matrix4, Transform};
        let mut model = picture();
        // Its x stays and its y goes up, on the plane of the front.
        let stand = |high: &mut [f32; 3], low: &mut [f32; 3]| {
            let [x, y, _] = split_sum(*high, *low);
            (*high, *low) = split_f64([x, N, y - N]);
        };
        model.corners.iter_mut().zip(&mut model.corners_low).for_each(|(high, low)| stand(high, low));
        model.verts.iter_mut().for_each(|vertex| stand(&mut vertex.pos, &mut vertex.pos_low));
        let front = Transform::from_matrix(Matrix4 {
            m: [[1.0, 0.0, 0.0, E], [0.0, 0.0, -1.0, N], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]],
        });
        let square = |low: f64, high: f64| {
            let ring = [[low, low], [high, low], [high, high], [low, high]];
            Clip::on_plan(&ring).transformed(&front)
        };
        model.turned_cuts = model.turned_cuts_among(&[square(-5.0, 105.0), square(-9.0, 50.0)]);
        assert_eq!(model.turned_cuts.len(), 1, "the one around it all does not cut");
        assert!(model.is_cut());
        let shown = model.shown_triangles();
        let place = |vertex: &ImageQuadVertex| {
            let [x, y, z] = split_sum(vertex.pos, vertex.pos_low);
            assert!((y - N).abs() < 1e-6, "{y}");
            DVec2::new(x - E, z)
        };
        let area: f64 = shown
            .as_chunks::<3>()
            .0
            .iter()
            .map(|triangle| {
                let [a, b, c] = triangle.each_ref().map(place);
                (b - a).perp_dot(c - a).abs() / 2.0
            })
            .sum();
        assert!((area - 2500.0).abs() < 0.01, "a quarter of it, {area}");
        for vertex in &shown {
            let at = place(vertex);
            let pixel = DVec2::new(at.x / 100.0, 1.0 - at.y / 100.0);
            let found = DVec2::from(vertex.uv.map(f64::from));
            assert!(found.abs_diff_eq(pixel, 1e-6), "{vertex:?} at {pixel:?}");
        }
    }

    /// The outline lies on the plane of the picture, whatever its height and slope.
    #[test]
    fn an_outline_meets_the_plane_of_the_picture() {
        let mut model = picture();
        for (corner, height) in model.corners.iter_mut().zip([10.0, 60.0, 60.0, 10.0]) {
            corner[2] = height;
        }
        let placed = model
            .outline_on_plane(&square(20.0, 40.0))
            .expect("a plane");
        let heights: Vec<f64> = placed.iter().map(|point| point[2]).collect();
        for (found, expected) in heights.iter().zip([20.0, 30.0, 30.0, 20.0]) {
            assert!((found - expected).abs() < 1e-6, "{heights:?}");
        }
        for (corner, height) in model.corners.iter_mut().zip([0.0, 0.0, 9.0, 9.0]) {
            (corner[1], corner[2]) = (N as f32, height);
        }
        assert!(
            model.outline_on_plane(&square(20.0, 40.0)).is_none(),
            "it stands upright"
        );
    }
}
