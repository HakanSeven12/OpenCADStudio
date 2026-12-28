//! The parts of an alignment the drawing library leaves undrawn, and their
//! lengths.
//!
//! The library draws an alignment as runs of solved points. A transition
//! of a shape it does not decode is not drawn, nor is a transition between
//! two curves of a shape other than the clothoid, nor an element it cannot
//! solve, nor what is carried on from the end of any of these: the
//! drawn pieces then stop on one side of the part and start again on the
//! other. Measuring along the drawn pieces across that gap (a straight
//! chord, or nothing) gives every station after it short by the part's
//! length. This module says where each gap is and, where the alignment's
//! design stores it, the length it has, so the stations after it count on
//! from there; where the length is not stored, the stations after it are
//! not known, and nothing may be read past it.

use document::classes::aec::civil::{AlignmentElement, AlignmentElementKind as Kind, AlignmentPiece, SpiralShape};
use document::classes::ToolsetEntity;
use document::types::Vector2;

/// Two drawn pieces whose ends are farther apart than this do not meet:
/// there is an undrawn part between them. (The library's own short chords
/// stand up to a millimetre off the next piece.)
pub const GAP: f64 = 0.01;

/// One undrawn part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gap {
    /// The drawn piece it follows (an index into the pieces given), or
    /// `None` when it comes before the first drawn piece.
    pub after: Option<usize>,
    /// Its length along the alignment, as the design stores it; `None`
    /// when the design does not store it (the stations after it are then
    /// not known).
    pub length: Option<f64>,
}

/// The undrawn parts of alignment `alignment`, whose drawn pieces are
/// `pieces` (as `alignment_pieces_with_curvature` gives them, the pieces
/// of fewer than two points left out), in their order along it.
pub fn gaps(alignment: &ToolsetEntity, pieces: &[(AlignmentPiece, f64, Vec<Vector2>)]) -> Vec<Gap> {
    gaps_of(&linked(alignment.alignment_elements().unwrap_or_default()), pieces)
}

/// The undrawn parts of an alignment of `elements` (in their order along
/// it) whose drawn pieces are `pieces`.
fn gaps_of(elements: &[AlignmentElement], pieces: &[(AlignmentPiece, f64, Vec<Vector2>)]) -> Vec<Gap> {
    let mut out = Vec::new();
    if pieces.is_empty() {
        return out;
    }
    // The runs of elements the library does not draw, with their stored
    // lengths; a run is known only when every element in it stores its
    // length. What is carried on from a run's end belongs to it: the
    // library has no place to carry it on from.
    let mut runs: Vec<(usize, usize, Option<f64>)> = Vec::new();
    for (i, e) in elements.iter().enumerate() {
        let before = i.checked_sub(1).and_then(|b| end_radius(&elements[b].kind));
        let open = runs.last().is_some_and(|r| r.1 == i);
        let length = match undrawn(&e.kind, before) {
            Some(length) => length,
            None if open && !placed_on_its_own(&e.kind) => None,
            None => continue,
        };
        if open {
            let run = runs.last_mut().expect("an open run");
            (run.1, run.2) = (i + 1, run.2.zip(length).map(|(a, l)| a + l));
        } else {
            runs.push((i, i + 1, length));
        }
    }
    let apart = |a: Vector2, b: Vector2| (a.x - b.x).hypot(a.y - b.y) > GAP;
    let mut leading = runs.first().filter(|r| r.0 == 0).map(|r| r.2);
    let mut trailing = runs.last().filter(|r| r.1 == elements.len() && r.0 > 0).map(|r| r.2);
    // An end the library could not solve for another reason: the drawn line
    // does not reach the point the design stores for it.
    if let (Some(first), Some(last)) = (elements.first(), elements.last()) {
        let (from, to) = (pieces[0].2[0], *pieces[pieces.len() - 1].2.last().expect("two points"));
        if leading.is_none() && first.previous == 0 && stored_start(&first.kind).is_some_and(|p| apart(p, from)) {
            leading = Some(None);
        }
        if trailing.is_none() && last.next == 0 && stored_end(&last.kind).is_some_and(|p| apart(p, to)) {
            trailing = Some(None);
        }
    }
    let inner: Vec<Option<f64>> = runs.iter().filter(|r| r.0 > 0 && r.1 < elements.len()).map(|r| r.2).collect();

    if let Some(length) = leading {
        out.push(Gap { after: None, length });
    }
    let ends: Vec<usize> = (0..pieces.len() - 1)
        .filter(|&k| {
            let (a, b) = (pieces[k].2.last().expect("two points"), pieces[k + 1].2[0]);
            apart(*a, b)
        })
        .collect();
    // Each gap between drawn pieces takes the length of the undrawn run in
    // the same place; when the two do not pair one to one (an element the
    // library could not solve), no gap's length is known.
    let paired = ends.len() == inner.len();
    for (n, &k) in ends.iter().enumerate() {
        let (a, b) = (pieces[k].2.last().expect("two points"), pieces[k + 1].2[0]);
        let chord = (a.x - b.x).hypot(a.y - b.y);
        let length = if paired { inner[n].filter(|l| *l + 1e-6 >= chord) } else { None };
        out.push(Gap { after: Some(k), length });
    }
    if let Some(length) = trailing {
        out.push(Gap { after: Some(pieces.len() - 1), length });
    }
    out
}

/// The elements in their order along the alignment, by their links; as
/// stored when the links do not make one chain.
fn linked(elements: Vec<AlignmentElement>) -> Vec<AlignmentElement> {
    let mut ordered = Vec::with_capacity(elements.len());
    let mut at = elements.iter().find(|e| e.previous == 0);
    while let Some(e) = at.filter(|_| ordered.len() < elements.len()) {
        ordered.push(e.clone());
        at = (e.next != 0).then(|| elements.iter().find(|n| n.id == e.next)).flatten();
    }
    if ordered.len() == elements.len() {
        ordered
    } else {
        elements
    }
}

/// Whether the library leaves an element undrawn, and the length the design
/// stores for it: `None` for an element it draws, `Some(None)` for one it
/// does not draw whose length is not stored. `before` is the signed radius
/// the element before ends with ([`end_radius`]).
fn undrawn(kind: &Kind, before: Option<f64>) -> Option<Option<f64>> {
    match kind {
        Kind::SpiralIn { length, shape, .. } | Kind::SpiralOut { length, shape, .. } if !shape.solved() => Some(Some(*length)),
        Kind::CompoundSpiral { start_radius, end_radius, length, shape, .. } => {
            (!transition_drawn(curved(*start_radius, false), curved(*end_radius, false), *length, *shape)).then_some(Some(*length))
        }
        Kind::PlacedSpiral { end_radius, length, clockwise, shape } => {
            (!transition_drawn(before, curved(*end_radius, *clockwise), *length, *shape)).then_some(Some(*length))
        }
        Kind::BestFitArc { .. } | Kind::Other { .. } => Some(None),
        _ => None,
    }
}

/// Whether the library draws a transition of `shape` between two signed
/// radii (`None`: straight). A clothoid it always draws; any other shape
/// only out of or into a straight, or at one radius throughout, and the
/// sine half-wave only while its tangent offset grows with its length.
fn transition_drawn(from: Option<f64>, to: Option<f64>, length: f64, shape: SpiralShape) -> bool {
    if shape == SpiralShape::Clothoid {
        return true;
    }
    if !shape.solved() {
        return false;
    }
    match (from, to) {
        _ if length <= 1e-9 => true,
        (None, None) => true,
        (Some(a), Some(b)) => a == b,
        (Some(r), None) | (None, Some(r)) => {
            let x = (1.0 / 3.0 - 3.0 / (2.0 * std::f64::consts::PI.powi(2))) / 8.0;
            shape != SpiralShape::SineHalfWave || 3.0 * x * length * length < r * r
        }
    }
}

/// A stored radius with its side, or `None` for a straight.
fn curved(radius: f64, clockwise: bool) -> Option<f64> {
    (radius.is_finite() && radius > 0.0 && radius < 1e12).then_some(if clockwise { -radius } else { radius })
}

/// The signed radius an element ends with: `None` for a straight end, not a
/// number for a curve whose radius or side the element does not store.
fn end_radius(kind: &Kind) -> Option<f64> {
    match kind {
        Kind::SpiralIn { radius, clockwise, .. } | Kind::FloatingArc { radius, clockwise, .. } | Kind::FloatingSpiralCurve { radius, clockwise, .. } => curved(*radius, *clockwise),
        Kind::CompoundSpiral { end_radius, clockwise, .. } | Kind::PlacedSpiral { end_radius, clockwise, .. } => curved(*end_radius, *clockwise),
        Kind::FloatingSpiralCurveTo { .. } | Kind::FloatingSpiralSpiralCurve { .. } | Kind::FloatingReverseSpiralsThrough { .. } => Some(f64::NAN),
        kind => kind.is_arc().then_some(f64::NAN),
    }
}

/// The point an alignment starting with this element starts at, where the
/// element stores it.
fn stored_start(kind: &Kind) -> Option<Vector2> {
    match kind {
        Kind::FixedLine { start, .. }
        | Kind::FixedArc { start, .. }
        | Kind::SpiralIn { start, .. }
        | Kind::CompoundSpiral { start, .. }
        | Kind::LineSpiralInto { start, .. }
        | Kind::FloatingLineFrom { start }
        | Kind::FloatingArcFromPoint { start, .. } => Some(*start),
        _ => None,
    }
}

/// The point an alignment ending with this element ends at, where the
/// element stores it.
fn stored_end(kind: &Kind) -> Option<Vector2> {
    match kind {
        Kind::FixedLine { end, .. }
        | Kind::FixedArc { end, .. }
        | Kind::FloatingLineTo { end }
        | Kind::FloatingArcToPoint { end, .. }
        | Kind::FloatingArcThrough { end }
        | Kind::FloatingArcToDirection { end, .. }
        | Kind::FloatingSpiralCurveTo { end, .. }
        | Kind::FloatingSpiralSpiralCurve { end, .. }
        | Kind::FloatingReverseSpiralsThrough { end, .. } => Some(*end),
        _ => None,
    }
}

/// Whether the library places this element from what it stores itself,
/// not from where the element before it ends.
fn placed_on_its_own(kind: &Kind) -> bool {
    matches!(
        kind,
        Kind::FixedLine { .. }
            | Kind::FixedArc { .. }
            | Kind::SpiralIn { .. }
            | Kind::CompoundSpiral { .. }
            | Kind::LineSpiralInto { .. }
            | Kind::FloatingLineFrom { .. }
            | Kind::FloatingArcFromPoint { .. }
            | Kind::FloatingLineOnNext { .. }
            | Kind::FloatingArcOnNext { .. }
            | Kind::OffsetSpiral { .. }
            | Kind::Circle { .. }
            | Kind::Points { .. }
    )
}

/// Test help: alignments with a part the library does not draw, made from
/// drawn ones (no drawing tool writes a shape it does not decode).
#[cfg(any(test, feature = "test-hooks"))]
mod undrawn_for_tests {
    use super::*;

    /// A transition shape the library keeps but does not draw.
    const UNDRAWN: i32 = 264;

    /// The bit at `i` of `data`, the first bit of a byte its highest.
    fn bit(data: &[u8], i: usize) -> bool {
        data[i / 8] & (0x80 >> (i % 8)) != 0
    }

    /// Whether a full 32-bit long (code `00`, then four bytes low first)
    /// holding `value` starts at bit `i`.
    fn long_at(data: &[u8], i: usize, value: i32) -> bool {
        if i + 34 > data.len() * 8 || bit(data, i) || bit(data, i + 1) {
            return false;
        }
        value.to_le_bytes().iter().enumerate().all(|(b, byte)| (0..8).all(|k| bit(data, i + 2 + b * 8 + k) == (byte & (0x80 >> k) != 0)))
    }

    fn shapes_of(data: &ToolsetEntity) -> Vec<i32> {
        data.alignment_elements()
            .unwrap()
            .iter()
            .filter_map(|el| match &el.kind {
                Kind::SpiralIn { shape, .. } | Kind::SpiralOut { shape, .. } | Kind::FreeSpiralCurveSpiral { shape, .. } => Some(shape.code()),
                _ => None,
            })
            .collect()
    }

    /// Every transition of alignment `h` given the undrawn shape code: each
    /// stored clothoid code (256) whose change turns one transition's shape
    /// into the undrawn one, and nothing else, is changed.
    pub fn undraw(doc: &mut document::Document, h: document::Handle) {
        let document::EntityType::Extended(x) = doc.get_entity_mut(h).expect("the alignment") else { panic!("an alignment") };
        let document::entities::ExtendedEntityData::Civil(data) = &mut x.data else { panic!("an alignment") };
        let before = shapes_of(data);
        let (start, end) = {
            let (_, s, e) = data.main_stream().unwrap();
            (s, e)
        };
        let mut changed = 0;
        for i in start..end.saturating_sub(34) {
            if !long_at(data.raw_dwg_data.as_ref().unwrap(), i, 256) {
                continue;
            }
            let mut trial = data.clone();
            let bytes = trial.raw_dwg_data.as_mut().unwrap();
            // 256 to 264: the first byte 0x00 becomes 0x08.
            let at = i + 2 + 4;
            bytes[at / 8] |= 0x80 >> (at % 8);
            let after = shapes_of(&trial);
            let differing = before.iter().zip(&after).filter(|(a, b)| a != b).count();
            if after.len() == before.len() && differing == changed + 1 && after.iter().filter(|c| **c == UNDRAWN).count() == changed + 1 {
                *data = trial;
                changed += 1;
            }
        }
        assert_eq!(changed, before.len(), "every transition given the undrawn shape");
    }
}
#[cfg(any(test, feature = "test-hooks"))]
pub use undrawn_for_tests::undraw;

#[cfg(test)]
#[path = "alignment_gaps_tests.rs"]
mod tests;
