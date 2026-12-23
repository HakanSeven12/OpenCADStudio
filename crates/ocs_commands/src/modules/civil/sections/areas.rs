//! The cut and the fill between two surfaces in one section, worked out
//! exactly from the two lines: the section is split at every break of
//! either line and where the lines cross, and each piece is a trapezoid.
//! Where a surface is not there, that part is left out and named.

use super::section::{Line, Point};

/// A part of the section left out because a surface is not there.
#[derive(Clone, Debug, PartialEq)]
pub struct Gap {
    pub from: f64,
    pub to: f64,
    /// The surfaces missing there.
    pub missing: Vec<String>,
}

/// The areas between two surfaces in one section.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Areas {
    pub cut: f64,
    pub fill: f64,
    pub cut_width: f64,
    pub fill_width: f64,
    /// The offset of the centroid of the cut; none without cut.
    pub cut_centroid: Option<f64>,
    pub fill_centroid: Option<f64>,
    pub gaps: Vec<Gap>,
}

/// Offsets this close are one break.
const SAME: f64 = 1e-9;

/// Gaps narrower than this are not named.
const SLIVER: f64 = 1e-3;

/// The level of `line` over the whole of `x0..x1`, as the straight piece
/// that covers it; none where the surface is not there.
fn covering(segments: &[(Point, Point)], x0: f64, x1: f64) -> Option<(Point, Point)> {
    segments.iter().copied().find(|(a, b)| a.offset <= x0 + SAME && b.offset >= x1 - SAME)
}

fn level((a, b): (Point, Point), x: f64) -> f64 {
    if b.offset == a.offset {
        a.level
    } else {
        a.level + (b.level - a.level) * (x - a.offset) / (b.offset - a.offset)
    }
}

fn segments(line: &Line) -> Vec<(Point, Point)> {
    line.pieces.iter().flat_map(|p| p.windows(2).map(|w| (w[0], w[1]))).filter(|(a, b)| b.offset > a.offset).collect()
}

/// The areas between `base` and `design` over `-left..right`: fill where
/// the design is above the base.
pub fn between(base: &Line, design: &Line, left: f64, right: f64) -> Areas {
    let (bs, ds) = (segments(base), segments(design));
    let mut breaks: Vec<f64> = vec![-left, right];
    breaks.extend(bs.iter().chain(&ds).flat_map(|(a, b)| [a.offset, b.offset]));
    breaks.retain(|x| *x >= -left - SAME && *x <= right + SAME);
    breaks.sort_by(f64::total_cmp);
    breaks.dedup_by(|b, a| (*b - *a).abs() <= SAME);
    let mut out = Areas::default();
    let (mut cut_moment, mut fill_moment) = (0.0, 0.0);
    let gap = |from: f64, to: f64, missing: Vec<String>, gaps: &mut Vec<Gap>| match gaps.last_mut() {
        // Neighbouring pieces with the same surfaces missing are one gap.
        Some(g) if (g.to - from).abs() <= SAME && g.missing == missing => g.to = to,
        _ => gaps.push(Gap { from, to, missing }),
    };
    for w in breaks.windows(2) {
        let (x0, x1) = (w[0], w[1]);
        match (covering(&bs, x0, x1), covering(&ds, x0, x1)) {
            (None, None) => gap(x0, x1, vec![base.name.clone(), design.name.clone()], &mut out.gaps),
            (None, Some(_)) => gap(x0, x1, vec![base.name.clone()], &mut out.gaps),
            (Some(_), None) => gap(x0, x1, vec![design.name.clone()], &mut out.gaps),
            (Some(b), Some(d)) => {
                let (h0, h1) = (level(d, x0) - level(b, x0), level(d, x1) - level(b, x1));
                // Where the lines cross inside the piece it is split there.
                let pieces = if h0 * h1 < 0.0 {
                    let x = x0 + (x1 - x0) * h0 / (h0 - h1);
                    vec![(x0, x, h0, 0.0), (x, x1, 0.0, h1)]
                } else {
                    vec![(x0, x1, h0, h1)]
                };
                for (a, z, ha, hz) in pieces {
                    // A trapezoid of heights ha and hz over a..z, and the
                    // offset of its centroid.
                    let area = (ha + hz) / 2.0 * (z - a);
                    if area == 0.0 {
                        continue;
                    }
                    let centroid = a + (z - a) * (ha + 2.0 * hz) / (3.0 * (ha + hz));
                    if area > 0.0 {
                        out.fill += area;
                        out.fill_width += z - a;
                        fill_moment += area * centroid;
                    } else {
                        out.cut -= area;
                        out.cut_width += z - a;
                        cut_moment -= area * centroid;
                    }
                }
            }
        }
    }
    // A sliver narrower than a millimetre is the surfaces' own rounding at
    // an edge (an arc's chords), not a missing part worth naming.
    out.gaps.retain(|g| g.to - g.from >= SLIVER);
    out.cut_centroid = (out.cut > 0.0).then(|| cut_moment / out.cut);
    out.fill_centroid = (out.fill > 0.0).then(|| fill_moment / out.fill);
    out
}
