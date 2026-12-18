//! Composite surfaces worked out in one pass from all their sources: the
//! lowest or the highest of them everywhere.
//!
//! A composite pasted in order (the later surface wins where it has
//! triangles) is a TIN surface with paste definitions, built by
//! [`crate::build::build_pasting`]. Lowest and highest have no such
//! definition: the result is worked out here, from the sources' drawn
//! triangles, as one static surface.
//!
//! All sources are cut together by the exact merge overlay
//! ([`crate::overlay`]): along every triangle edge of every source and
//! along every line where two overlapping triangles cross, so each triangle
//! of the result lies on the plane of the source that is lowest (highest)
//! all over it. No point of any source is below the lowest (above the
//! highest), and there is no step or gap along a crossing. Outside a
//! source's area the others carry on; where none is, the result has a hole.
//! Where a lower source ends inside a higher one, the step up to the higher
//! one is a wall 1 mm wide outside the lower one's edge (a TIN holds no
//! vertical face), so the wall too stays at or below every source.

use crate::overlay::{overlay, MergeKeep};
use crate::{invalid, Error, Tin, Vector3};

/// Which source a composite keeps where its sources overlap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extreme {
    /// The lowest source at every point.
    Lowest,
    /// The highest source at every point.
    Highest,
}

/// The lowest (or highest) of `sources`, each one surface's drawn
/// triangles in drawing units of `unit` metres, as one static surface: its
/// points, its counter-clockwise triangles and which of them are drawn
/// (none where no source is). One source gives a copy of it. Refused when
/// no source is given, a source has no triangles, or a source's own
/// triangles overlap.
pub fn extreme_surface(
    sources: &[Vec<[Vector3; 3]>],
    which: Extreme,
    unit: f64,
) -> Result<Tin, Error> {
    if sources.is_empty() {
        return Err(invalid("a composite needs one or more surfaces"));
    }
    if sources.iter().any(Vec::is_empty) {
        return Err(invalid("a source surface has no triangles"));
    }
    let keep = match which {
        Extreme::Lowest => MergeKeep::Minimum,
        Extreme::Highest => MergeKeep::Maximum,
    };
    let (vertices, triangles, hidden) = overlay(sources, keep, unit)?;
    Ok(Tin {
        vertices,
        triangles,
        drawn: hidden.iter().map(|h| !h).collect(),
    })
}

#[cfg(test)]
#[path = "composite_tests.rs"]
mod tests;
