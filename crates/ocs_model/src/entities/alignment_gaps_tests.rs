//! Where the undrawn parts of an alignment are, from its elements and its
//! drawn pieces: made-up elements near E 500,000, N 6,900,000.

use super::*;

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;
const UNDRAWN: SpiralShape = SpiralShape::Other(264);

fn v(x: f64, y: f64) -> Vector2 {
    Vector2::new(E + x, N + y)
}

fn element(id: i16, kind: Kind) -> AlignmentElement {
    AlignmentElement { id, previous: id - 1, next: id + 1, kind }
}

fn line(a: Vector2, b: Vector2) -> Kind {
    Kind::FixedLine { start: a, end: b }
}

fn spiral_in(length: f64, shape: SpiralShape) -> Kind {
    Kind::SpiralIn { start: v(0.0, 0.0), direction: Vector2::new(1.0, 0.0), length, radius: 60.0, clockwise: false, shape }
}

fn spiral_out(length: f64, shape: SpiralShape) -> Kind {
    Kind::SpiralOut { radius: 60.0, length, clockwise: false, shape }
}

fn arc(a: Vector2, b: Vector2) -> Kind {
    Kind::FixedArc { start: a, mid: Vector2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0 + 1.0), end: b }
}

fn piece(kind: AlignmentPiece, a: Vector2, b: Vector2) -> (AlignmentPiece, f64, Vec<Vector2>) {
    (kind, 0.0, vec![a, b])
}

fn chain(kinds: Vec<Kind>) -> Vec<AlignmentElement> {
    let n = kinds.len() as i16;
    let mut out: Vec<AlignmentElement> = kinds.into_iter().enumerate().map(|(i, k)| element(i as i16 + 1, k)).collect();
    out[0].previous = 0;
    out[n as usize - 1].next = 0;
    out
}

/// Line, undrawn spiral in, arc, undrawn spiral out, line: two gaps between
/// drawn pieces, each its spiral's length.
#[test]
fn two_undrawn_spirals_between_drawn_pieces() {
    let elements = chain(vec![line(v(0.0, 0.0), v(10.0, 0.0)), spiral_in(20.0, UNDRAWN), arc(v(29.5, 1.0), v(50.0, 9.0)), spiral_out(30.0, UNDRAWN), line(v(75.0, 25.0), v(85.0, 35.0))]);
    let pieces = [
        piece(AlignmentPiece::Line, v(0.0, 0.0), v(10.0, 0.0)),
        piece(AlignmentPiece::Curve, v(29.5, 1.0), v(50.0, 9.0)),
        piece(AlignmentPiece::Line, v(75.0, 25.0), v(85.0, 35.0)),
    ];
    assert_eq!(gaps_of(&elements, &pieces), vec![Gap { after: Some(0), length: Some(20.0) }, Gap { after: Some(1), length: Some(30.0) }]);
}

/// An undrawn spiral first and last: a gap before the first drawn piece
/// and one after the last.
#[test]
fn undrawn_parts_at_the_start_and_at_the_end() {
    let elements = chain(vec![spiral_in(20.0, UNDRAWN), arc(v(30.0, 1.0), v(50.0, 9.0)), spiral_out(30.0, UNDRAWN)]);
    let pieces = [piece(AlignmentPiece::Curve, v(30.0, 1.0), v(50.0, 9.0))];
    assert_eq!(gaps_of(&elements, &pieces), vec![Gap { after: None, length: Some(20.0) }, Gap { after: Some(0), length: Some(30.0) }]);
}

/// Two undrawn spirals in a row make one gap of both lengths.
#[test]
fn undrawn_parts_next_to_each_other_are_one_gap() {
    let elements = chain(vec![line(v(0.0, 0.0), v(10.0, 0.0)), spiral_out(20.0, UNDRAWN), spiral_in(25.0, UNDRAWN), line(v(50.0, 5.0), v(60.0, 5.0))]);
    let pieces = [piece(AlignmentPiece::Line, v(0.0, 0.0), v(10.0, 0.0)), piece(AlignmentPiece::Line, v(50.0, 5.0), v(60.0, 5.0))];
    assert_eq!(gaps_of(&elements, &pieces), vec![Gap { after: Some(0), length: Some(45.0) }]);
}

/// The length is not known when the element after the undrawn part is
/// carried on from its end (the library could not place it either), when
/// the stored length is shorter than the gap's chord, and when the gaps
/// and the undrawn parts do not pair one to one.
#[test]
fn lengths_not_known() {
    let pieces = [piece(AlignmentPiece::Line, v(0.0, 0.0), v(10.0, 0.0)), piece(AlignmentPiece::Line, v(40.0, 0.0), v(50.0, 0.0))];
    let carried = chain(vec![line(v(0.0, 0.0), v(10.0, 0.0)), spiral_out(20.0, UNDRAWN), Kind::FloatingLine { length: 5.0 }, line(v(40.0, 0.0), v(50.0, 0.0))]);
    assert_eq!(gaps_of(&carried, &pieces), vec![Gap { after: Some(0), length: None }]);
    let short = chain(vec![line(v(0.0, 0.0), v(10.0, 0.0)), spiral_out(20.0, UNDRAWN), line(v(40.0, 0.0), v(50.0, 0.0))]);
    assert_eq!(gaps_of(&short, &pieces), vec![Gap { after: Some(0), length: None }], "20 m cannot span a 30 m chord");
    let unpaired = chain(vec![line(v(0.0, 0.0), v(10.0, 0.0)), line(v(40.0, 0.0), v(50.0, 0.0))]);
    assert_eq!(gaps_of(&unpaired, &pieces), vec![Gap { after: Some(0), length: None }], "a gap no undrawn element explains");
}

/// Every part drawn, and drawn shapes: no gap; a millimetre between
/// pieces (the library's own chords) is not one.
#[test]
fn nothing_undrawn() {
    let elements = chain(vec![line(v(0.0, 0.0), v(10.0, 0.0)), spiral_in(20.0, SpiralShape::Bloss), line(v(30.0, 1.0), v(40.0, 1.0))]);
    let pieces = [
        piece(AlignmentPiece::Line, v(0.0, 0.0), v(10.0, 0.0)),
        piece(AlignmentPiece::Spiral, v(10.0, 0.0), v(30.0, 1.0)),
        piece(AlignmentPiece::Line, v(30.0, 1.0007), v(40.0, 1.0)),
    ];
    assert!(gaps_of(&elements, &pieces).is_empty());
}

fn compound(end_radius: f64, shape: SpiralShape) -> Kind {
    Kind::CompoundSpiral { start: v(0.0, 0.0), direction: Vector2::new(1.0, 0.0), start_radius: 240.0, end_radius, length: 24.0, clockwise: false, shape }
}

/// The library draws a transition between two curves as a clothoid or at
/// one radius only: a Bloss between two radii is a gap of its own length
/// first in the alignment, last in it and between two lines (#5941).
#[test]
fn a_shaped_transition_between_two_curves_is_undrawn() {
    let (a, b) = (v(23.93, 1.56), v(53.59, 6.04));
    let drawn = [piece(AlignmentPiece::Line, a, b)];
    let bloss = || compound(120.0, SpiralShape::Bloss);
    assert_eq!(gaps_of(&chain(vec![bloss(), line(a, b)]), &drawn), vec![Gap { after: None, length: Some(24.0) }]);
    assert_eq!(gaps_of(&chain(vec![line(a, b), bloss()]), &drawn), vec![Gap { after: Some(0), length: Some(24.0) }]);
    let two = [piece(AlignmentPiece::Line, v(-10.0, 0.0), v(0.0, 0.0)), piece(AlignmentPiece::Line, a, b)];
    let between = chain(vec![line(v(-10.0, 0.0), v(0.0, 0.0)), bloss(), line(a, b)]);
    assert_eq!(gaps_of(&between, &two), vec![Gap { after: Some(0), length: Some(24.0) }]);
    for drawn_kind in [compound(120.0, SpiralShape::Clothoid), compound(240.0, SpiralShape::Bloss)] {
        let pieces = [piece(AlignmentPiece::Spiral, v(0.0, 0.0), a), piece(AlignmentPiece::Line, a, b)];
        assert!(gaps_of(&chain(vec![drawn_kind, line(a, b)]), &pieces).is_empty());
    }
}

/// A transition carried on from a curve is undrawn the same way, and what
/// is carried on from an undrawn end is undrawn with it, its length unknown.
#[test]
fn what_follows_an_undrawn_end_is_undrawn_with_it() {
    let placed = |shape| Kind::PlacedSpiral { end_radius: 120.0, length: 24.0, clockwise: false, shape };
    let curve = arc(v(0.0, 0.0), v(20.0, 0.0));
    let drawn = [piece(AlignmentPiece::Curve, v(0.0, 0.0), v(20.0, 0.0))];
    assert_eq!(gaps_of(&chain(vec![curve.clone(), placed(SpiralShape::Bloss)]), &drawn), vec![Gap { after: Some(0), length: Some(24.0) }]);
    let tail = chain(vec![curve, placed(SpiralShape::Bloss), Kind::FloatingLine { length: 5.0 }]);
    assert_eq!(gaps_of(&tail, &drawn), vec![Gap { after: Some(0), length: None }]);
}

/// An end that is not solved for another reason shows by the drawn line not
/// reaching the point stored for it.
#[test]
fn an_end_the_drawn_line_does_not_reach_is_a_gap() {
    let flat = Kind::FixedArc { start: v(0.0, 0.0), mid: v(5.0, 0.0), end: v(10.0, 0.0) };
    let drawn = [piece(AlignmentPiece::Line, v(10.0, 0.0), v(20.0, 0.0))];
    let elements = chain(vec![flat, line(v(10.0, 0.0), v(20.0, 0.0))]);
    assert_eq!(gaps_of(&elements, &drawn), vec![Gap { after: None, length: None }]);
}
