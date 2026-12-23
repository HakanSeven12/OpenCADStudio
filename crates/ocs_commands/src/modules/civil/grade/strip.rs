//! The strip between the start line and the new line: the triangles that
//! fill it, all facing up.
//!
//! The new line comes in pieces, and the strip is made piece by piece: no
//! triangle crosses a gap in the line.
//!
//! On the inside of a tight curve the new line can cross itself. Where it
//! does, the crossing is reported with the chainage and the folded
//! triangles are left out.

use ocs_tin::Vector3;

use super::extend::{GradePoint, LinePiece};
use super::geom::crossing;

/// A triangle of the strip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Triangle {
    /// The corners, anticlockwise seen from above, so that the triangle
    /// faces up.
    pub corners: [Vector3; 3],
}

/// Where the lines cross themselves.
#[derive(Clone, Copy, Debug)]
pub struct Fold {
    /// The chainage where they cross.
    pub chainage: f64,
    /// Where they cross, in plan.
    pub east: f64,
    pub north: f64,
    /// The pieces of the new line that cross: the first and the second.
    pub segments: (usize, usize),
}

/// The strip between the start line and the new line.
#[derive(Clone, Debug)]
pub struct Strip {
    /// The triangles, all facing up.
    pub triangles: Vec<Triangle>,
    /// Where the lines cross themselves. The triangles of those pieces are
    /// left out.
    pub folds: Vec<Fold>,
}

/// The strip between the start line and the new line, piece by piece.
///
/// The points of one piece are the points of the new line between two
/// gaps: the triangles of a piece are made from them, and no triangle
/// reaches from one piece to the next.
pub fn strip(pieces: &[LinePiece]) -> Strip {
    let mut triangles: Vec<Triangle> = Vec::new();
    let mut all_folds: Vec<Fold> = Vec::new();
    for piece in pieces {
        let piece_folds = folds(&piece.points);
        for (i, pair) in piece.points.windows(2).enumerate() {
            // A piece that crosses itself has no strip: the triangles
            // would be folded.
            if piece_folds.iter().any(|f| {
                f.segments.0 == i || f.segments.1 == i || f.segments.0 == i + 1 || f.segments.1 == i + 1
            }) {
                continue;
            }
            let a = &pair[0];
            let b = &pair[1];
            let start_a = Vector3::new(a.start_east, a.start_north, a.start_level);
            let start_b = Vector3::new(b.start_east, b.start_north, b.start_level);
            let new_a = Vector3::new(a.east, a.north, a.new_level);
            let new_b = Vector3::new(b.east, b.north, b.new_level);
            if let Some(t) = triangle(start_a, start_b, new_b) {
                triangles.push(t);
            }
            if let Some(t) = triangle(start_a, new_b, new_a) {
                triangles.push(t);
            }
        }
        all_folds.extend(piece_folds);
    }
    Strip {
        triangles,
        folds: all_folds,
    }
}

/// A triangle facing up: the corners anticlockwise seen from above.
fn triangle(a: Vector3, b: Vector3, c: Vector3) -> Option<Triangle> {
    let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if area == 0.0 {
        return None;
    }
    if area < 0.0 {
        Some(Triangle {
            corners: [a, c, b],
        })
    } else {
        Some(Triangle {
            corners: [a, b, c],
        })
    }
}

/// Where the new line crosses itself, and where it crosses the start line,
/// within one piece.
fn folds(points: &[GradePoint]) -> Vec<Fold> {
    let mut out: Vec<Fold> = Vec::new();
    let new_line: Vec<[f64; 2]> = points.iter().map(|p| [p.east, p.north]).collect();
    let start_line: Vec<[f64; 2]> = points
        .iter()
        .map(|p| [p.start_east, p.start_north])
        .collect();
    for i in 0..new_line.len().saturating_sub(1) {
        for j in (i + 2)..new_line.len().saturating_sub(1) {
            if let Some(point) = crossing(
                new_line[i],
                new_line[i + 1],
                new_line[j],
                new_line[j + 1],
            ) {
                out.push(Fold {
                    chainage: chainage_at(points, i, point, new_line[i], new_line[i + 1]),
                    east: point[0],
                    north: point[1],
                    segments: (i, j),
                });
            }
        }
        // The new line against the start line.
        for j in 0..start_line.len().saturating_sub(1) {
            if let Some(point) = crossing(
                new_line[i],
                new_line[i + 1],
                start_line[j],
                start_line[j + 1],
            ) {
                out.push(Fold {
                    chainage: chainage_at(points, i, point, new_line[i], new_line[i + 1]),
                    east: point[0],
                    north: point[1],
                    segments: (i, j),
                });
            }
        }
    }
    out
}

/// The chainage where a piece of the new line crosses at `point`.
fn chainage_at(
    points: &[GradePoint],
    piece: usize,
    point: [f64; 2],
    a: [f64; 2],
    b: [f64; 2],
) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let length = d[0].hypot(d[1]);
    if length == 0.0 {
        return points[piece].chainage;
    }
    let t = ((point[0] - a[0]) * d[0] + (point[1] - a[1]) * d[1]) / (length * length);
    let first = points[piece].chainage;
    let last = points
        .get(piece + 1)
        .map(|p| p.chainage)
        .unwrap_or(first);
    first + t * (last - first)
}
