//! A drawing's alignment and its layout profiles as the report takes them.
//!
//! The alignment is read as every alignment command reads it
//! ([`point_alignment::alignment_parts`]): its solved pieces, in their
//! order. Each piece becomes a piece of the report's geometry
//! ([`horizontal::from_pieces`]): a straight, an arc, or a transition re-made
//! from its shape's law ([`super::transition`]), the shape coming from the
//! alignment's design elements and checked against every solved point. A
//! part the drawing does not solve (a transition of an unknown shape) is
//! named and nothing is worked out along it.
//!
//! Where every transition is a clothoid, the solved pieces are also turned
//! into corners at intersection points by the same step that reads a design
//! file ([`landxml_read::horizontal`]), for the corners table.

use super::chainage::Chainages;
use super::horizontal::{self, ElementKind, Horizontal, PieceIn, Unread};
use super::transition::{Shape, Transition};
use crate::modules::civil::point_alignment::{self, AlignmentParts};
use document::classes::civil::{AlignmentElementKind as Kind, AlignmentPiece as Piece, ProfileForm, VerticalCurve};
use document::entities::ExtendedEntityData;
use document::EntityType;
use glam::DVec2;
use ocs_survey::alignment_in::{Alignment, Crest, Profile, StationEquation};
use ocs_survey::landxml_read::{self, Element};

/// The alignment as the report takes it, and what should be looked at.
#[derive(Debug)]
pub struct FromDrawing {
    /// The name, start chainage, equations and profiles; its vertices and
    /// corners only where the alignment also reads as corners.
    pub alignment: Alignment,
    /// The horizontal geometry, piece by piece.
    pub horizontal: Horizontal,
    /// The largest distance between the drawing's solved points and the
    /// report's geometry.
    pub largest_difference: f64,
    /// Things the user should know: what was read another way or left out.
    pub notes: Vec<String>,
}

/// How far the drawing's points may stand from the report's geometry
/// before it is said: a millimetre, the precision of a set-out.
pub const SAME_PLACE: f64 = 0.001;

/// An equation this close after the start (the drawing's own way of
/// storing a start chainage with equations) is read as the start chainage.
const START_EQUATION_WITHIN: f64 = 0.001 + 1e-9;

fn arch(e: &EntityType) -> Option<&document::classes::arch::ArchEntityData> {
    match e {
        EntityType::Extended(x) => match &x.data {
            ExtendedEntityData::Arch(a) => Some(a),
            _ => None,
        },
        _ => None,
    }
}

/// Alignment `e` of `document` with its layout profiles.
pub fn read(document: &document::Document, e: &EntityType) -> Result<FromDrawing, String> {
    let data = arch(e).ok_or_else(|| crate::t!("That is not an alignment.").into_owned())?;
    let parts = point_alignment::alignment_parts(e).ok_or_else(|| crate::t!("The alignment's geometry could not be read.").into_owned())?;
    if parts.pieces.is_empty() {
        return Err(crate::t!("The alignment's geometry could not be read.").into_owned());
    }
    let name = data.alignment_name().unwrap_or_default();
    let mut notes = Vec::new();
    let listed = listed(data);
    if listed.offset {
        notes.push(crate::t!("This is an offset alignment: its transitions are offsets of the main alignment's and are not read as transitions.").into_owned());
    }
    let (start_chainage, equations, shift) = chainages(&parts);
    let profiles = profiles(document, e.common().handle.value(), shift, &mut notes);
    let mut alignment = Alignment { name, start_chainage, equations, vertices: Vec::new(), first_arc: None, corners: Vec::new(), profiles };
    let read = read_pieces(&parts, &listed, &mut notes);
    let mut horizontal = horizontal::from_pieces(&read.pieces, Chainages::from_alignment(&alignment)).map_err(|why| crate::tf!("The alignment cannot be reported: {}.", why).into_owned())?;
    let largest_difference = read.largest_difference;
    notes.push(crate::tf!("Every solved point of the drawing's alignment is within {} m of the report's geometry.", format!("{largest_difference:.6}")).into_owned());
    if largest_difference > SAME_PLACE {
        notes.push(crate::tf!("The report's geometry is up to {} m from the drawing's alignment: check the spirals and curves.", format!("{largest_difference:.4}")).into_owned());
    }
    // A clothoid alignment that reads as corners also gets the corners table.
    let all_clothoids = horizontal.elements.iter().all(|e| match e.kind {
        ElementKind::Spiral(s) => s.shape == Shape::Clothoid,
        ElementKind::Unread(_) => false,
        _ => true,
    });
    if all_clothoids {
        if let Some(with_corners) = elements(&parts).ok().and_then(|e| landxml_read::horizontal(&e).ok()).map(|(vertices, first_arc, corners)| Alignment { vertices, first_arc, corners, ..alignment.clone() }) {
            if let Ok(built) = horizontal::build(&with_corners) {
                let same_pieces = built.elements.len() == horizontal.elements.len()
                    && built.elements.iter().zip(&horizontal.elements).all(|(a, b)| std::mem::discriminant(&a.kind) == std::mem::discriminant(&b.kind));
                if same_pieces && difference(&with_corners, &parts).is_ok_and(|d| d <= SAME_PLACE) {
                    horizontal.corners = built.corners;
                    alignment = with_corners;
                }
            }
        }
    }
    Ok(FromDrawing { alignment, horizontal, largest_difference, notes })
}

/// How far apart two solved pieces may start and end and still be one run:
/// the drawing repeats a piece's first point at a join only to within a
/// millionth of the coordinates (some millimetres here).
const GAP: f64 = 0.01;

/// How close a piece's drawn start must be to the true end of the piece
/// before it to be taken as that end.
const SNAP: f64 = 1e-4;

/// What the alignment's design elements say of its transitions: the
/// shapes they are made with, the shapes not known with their stored
/// lengths in order, and whether it is an offset alignment.
#[derive(Debug, Default)]
struct Listed {
    shapes: Vec<Shape>,
    unknown: Vec<(i32, Option<f64>)>,
    offset: bool,
}

fn listed(data: &document::classes::arch::ArchEntityData) -> Listed {
    let elements = data.alignment_elements().unwrap_or_default();
    // In the order of the alignment, by their links; as stored when the
    // links do not make one chain.
    let mut ordered = Vec::new();
    let mut at = elements.iter().find(|e| e.previous == 0);
    while let Some(e) = at {
        if ordered.len() > elements.len() {
            break;
        }
        ordered.push(e);
        at = (e.next != 0).then(|| elements.iter().find(|n| n.id == e.next)).flatten();
    }
    if ordered.len() != elements.len() {
        ordered = elements.iter().collect();
    }
    let mut out = Listed::default();
    for e in ordered {
        let (shape, length) = match &e.kind {
            Kind::OffsetSpiral { shape, .. } => {
                out.offset = true;
                (*shape, None)
            }
            Kind::LineSpiralInto { shape, .. } | Kind::FreeSpiralCurveSpiral { shape, .. } | Kind::FreeSpiral { shape } => (*shape, None),
            Kind::FreeSpiralSpiralCurves { shape, .. } | Kind::FreeSpiralLineSpiralCurves { shape, .. } | Kind::FloatingSpiralCurveTo { shape, .. } => (*shape, None),
            Kind::FloatingReverseSpiralsThrough { shape, .. } | Kind::FloatingSpiralSpiralCurve { shape, .. } => (*shape, None),
            Kind::SpiralIn { length, shape, .. } | Kind::SpiralOut { length, shape, .. } => (*shape, Some(*length)),
            Kind::CompoundSpiral { length, shape, .. } | Kind::PlacedSpiral { length, shape, .. } | Kind::FreeSpiralBetweenLines { length, shape, .. } => (*shape, Some(*length)),
            Kind::FloatingSpiralCurve { spiral, arc_length, shape, .. } | Kind::FloatingCurveSpiral { spiral, arc_length, shape, .. } => (*shape, Some(spiral + arc_length)),
            Kind::FreeSpiralSpiralLines { spiral_in, spiral_out, shape } => (*shape, Some(spiral_in + spiral_out)),
            Kind::FloatingSpiralLine { spiral, line, shape } => (*shape, Some(spiral + line)),
            Kind::SpiralCurveGroup { .. } => (document::classes::civil::SpiralShape::Clothoid, None),
            _ => continue,
        };
        match Shape::from_code(shape.code()) {
            Shape::Unknown(code) => out.unknown.push((code, length)),
            known if !out.shapes.contains(&known) => out.shapes.push(known),
            _ => {}
        }
    }
    if out.shapes.is_empty() {
        out.shapes.push(Shape::Clothoid);
    }
    out
}

/// Where a piece ends: the place, the direction and the curvature there.
#[derive(Clone, Copy, Debug)]
struct End {
    point: DVec2,
    heading: f64,
    curvature: f64,
}

/// What the piece after a transition says of its end.
#[derive(Clone, Copy, Debug)]
enum After {
    /// A straight or an arc: its curvature at the join.
    Curvature(f64),
    /// A transition turning the other way: they meet straight.
    Reverses,
    /// Nothing known.
    Unknown,
}

/// The pieces read, and the largest distance from a solved point to them.
struct Read {
    pieces: Vec<PieceIn>,
    largest_difference: f64,
}

/// The solved pieces as the report's pieces.
fn read_pieces(parts: &AlignmentParts, listed: &Listed, notes: &mut Vec<String>) -> Read {
    let pieces = &parts.pieces;
    let p = |v: DVec2| [v.x, v.y];
    let mut out: Vec<PieceIn> = Vec::new();
    let mut largest = 0.0f64;
    let mut before: Option<End> = None;
    let mut unknown = listed.unknown.iter();
    // The transitions drawn as chords, and the farthest a chord's corner
    // stands from the true curve.
    let mut chorded = (0usize, 0.0f64);
    for (i, (kind, curvature, points)) in pieces.iter().enumerate() {
        let first = points[0];
        if i > 0 {
            let last = *pieces[i - 1].2.last().expect("pieces have points");
            if last.distance(first) > GAP {
                // A part the drawing does not solve.
                let chord = last.distance(first);
                let (why, length) = match unknown.next() {
                    Some(&(code, Some(length))) if length + 1e-6 >= chord => (Unread::UnknownShape(code), Some(length)),
                    Some(&(code, _)) => (Unread::UnknownShape(code), None),
                    None => (Unread::NotSolved, None),
                };
                let Some(length) = length else {
                    out.push(PieceIn::Unread { start: p(last), end: p(first), length: chord, why });
                    notes.push(crate::t!("The length of a part not read is not known, so the chainages after it are not known: the report stops at its end.").into_owned());
                    return Read { pieces: out, largest_difference: largest };
                };
                notes.push(crate::t!("A part not read takes the length stored in the alignment's design: the chainages after it count on from that length.").into_owned());
                out.push(PieceIn::Unread { start: p(last), end: p(first), length, why });
                before = None;
            }
        }
        // A piece starts where the one before it truly ends when the
        // drawing agrees to a tenth of a millimetre: a curve's centre,
        // worked out from its two ends, is sensitive to a few hundredths of
        // a millimetre there. Where it does not (after a transition drawn
        // as chords), the piece keeps the drawing's start and the joins
        // table shows the gap.
        let start = match before {
            Some(b) if b.point.distance(first) <= SNAP => b.point,
            _ => first,
        };
        match kind {
            Piece::Line => {
                let end = points[points.len() - 1];
                out.push(PieceIn::Straight { start: p(start), end: p(end) });
                let d = end - start;
                before = Some(End { point: end, heading: d.y.atan2(d.x), curvature: 0.0 });
            }
            Piece::Curve => {
                let Some(arc) = drawn_arc(start, points, *curvature) else {
                    out.push(PieceIn::Unread { start: p(start), end: p(points[points.len() - 1]), length: chords(points), why: Unread::NotMatched });
                    before = None;
                    continue;
                };
                out.push(PieceIn::Arc { start: p(start), end: p(arc.end.point), centre: p(arc.centre), radius: arc.radius, turn: arc.turn });
                before = Some(arc.end);
            }
            Piece::Spiral => {
                let after = match pieces.get(i + 1) {
                    Some((_, _, next)) if next[0].distance(points[points.len() - 1]) > GAP => After::Unknown,
                    Some((Piece::Line, _, _)) => After::Curvature(0.0),
                    Some((Piece::Curve, k, next)) => match drawn_arc(next[0], next, *k) {
                        Some(arc) => After::Curvature(arc.curvature),
                        None => After::Unknown,
                    },
                    Some((Piece::Spiral, _, next)) if turning(next) * turning(points) < 0.0 => After::Reverses,
                    _ => After::Unknown,
                };
                let mut best: Option<Fitted> = None;
                for &shape in &listed.shapes {
                    if let Some(f) = fit(shape, start, points, before, after) {
                        if best.as_ref().is_none_or(|b| f.off < b.off) {
                            best = Some(f);
                        }
                    }
                }
                match best {
                    Some(Fitted { transition: t, off, chords_off }) if off <= SAME_PLACE => {
                        largest = largest.max(off);
                        if let Some(c) = chords_off {
                            chorded.0 += 1;
                            chorded.1 = chorded.1.max(c);
                        }
                        let end = t.end();
                        out.push(PieceIn::Transition(t));
                        before = Some(End { point: DVec2::from(end.point), heading: end.heading, curvature: t.k_end });
                    }
                    _ => {
                        out.push(PieceIn::Unread { start: p(start), end: p(points[points.len() - 1]), length: chords(points), why: Unread::NotMatched });
                        notes.push(crate::t!("A transition matches none of the shapes the alignment lists: it is named and its values are left out; its length is that of its solved points.").into_owned());
                        before = None;
                    }
                }
                continue;
            }
        }
        // The straight or arc against every solved point of it.
        if let Some(piece) = out.last() {
            for q in points {
                largest = largest.max(off_piece(piece, *q));
            }
        }
    }
    if chorded.0 > 0 {
        notes.push(
            crate::tf!(
                "The drawing draws {} transitions as short chords whose corners stand up to {} m off the true curve: the report gives the true curve, from the shape's own law.",
                chorded.0,
                format!("{:.6}", chorded.1)
            )
            .into_owned(),
        );
    }
    Read { pieces: out, largest_difference: largest }
}

/// A transition fitted to a solved piece: how far the piece's points are
/// from it as the drawing draws it, and, where the drawing draws it as
/// chords, how far the chords' corners are from the true curve.
struct Fitted {
    transition: Transition,
    off: f64,
    chords_off: Option<f64>,
}

/// The corners of the chords the drawing draws a shape given along the
/// curve with, at `n` equal steps: each chord as long as a circular arc
/// turning as much as the transition turns over the step, laid at the
/// direction halfway along the step.
fn chords_of(t: &Transition, n: usize) -> Option<Vec<DVec2>> {
    let ds = t.arc_length() / n as f64;
    let mut p = DVec2::from(t.start);
    let mut out = Vec::with_capacity(n + 1);
    out.push(p);
    for i in 0..n {
        let (h0, h1, mid) = (t.heading_at(i as f64 * ds)?, t.heading_at((i + 1) as f64 * ds)?, t.heading_at((i as f64 + 0.5) * ds)?);
        let half = (h1 - h0) / 2.0;
        let chord = if half.abs() < 1e-12 { ds } else { ds * half.sin() / half };
        p += DVec2::new(mid.cos(), mid.sin()) * chord;
        out.push(p);
    }
    Some(out)
}

/// The length of a run of solved points.
fn chords(points: &[DVec2]) -> f64 {
    points.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// Which way a run of points turns: positive to the left.
fn turning(points: &[DVec2]) -> f64 {
    points.windows(3).map(|w| (w[1] - w[0]).perp_dot(w[2] - w[1])).sum()
}

/// How far a point stands from a straight or an arc.
fn off_piece(piece: &PieceIn, q: DVec2) -> f64 {
    match piece {
        PieceIn::Straight { start, end } => {
            let (a, b) = (DVec2::from(*start), DVec2::from(*end));
            let d = (b - a).normalize_or_zero();
            let t = (q - a).dot(d).clamp(0.0, a.distance(b));
            q.distance(a + d * t)
        }
        PieceIn::Arc { centre, radius, .. } => (q.distance(DVec2::from(*centre)) - radius).abs(),
        _ => 0.0,
    }
}

/// An arc of the drawing: its centre, radius, turn and where it ends.
struct DrawnArc {
    centre: DVec2,
    radius: f64,
    turn: f64,
    curvature: f64,
    end: End,
}

/// The arc through a curve's solved points from `start`, with the radius
/// it was solved with.
fn drawn_arc(start: DVec2, points: &[DVec2], curvature: f64) -> Option<DrawnArc> {
    let (centre, clockwise) = arc(start, points, curvature)?;
    let radius = start.distance(centre);
    let sign = if clockwise { -1.0 } else { 1.0 };
    let angle = |v: DVec2| (v - centre).y.atan2((v - centre).x);
    let sweep = (angle(points[points.len() - 1]) - angle(start)) * sign;
    let turn = sign * sweep.rem_euclid(std::f64::consts::TAU);
    let end_angle = angle(start) + turn;
    let end = centre + DVec2::new(end_angle.cos(), end_angle.sin()) * radius;
    let heading = end_angle + sign * std::f64::consts::FRAC_PI_2;
    Some(DrawnArc { centre, radius, turn, curvature: sign / radius, end: End { point: end, heading, curvature: sign / radius } })
}

/// The transition of `shape` that best fits a solved piece starting at
/// `start`, and the largest distance from its points to it. What the
/// pieces either side give is held; the rest (the length, and the
/// curvature or direction nothing gives) is fitted to every point.
fn fit(shape: Shape, start: DVec2, points: &[DVec2], before: Option<End>, after: After) -> Option<Fitted> {
    let mut best = fit_drawn(shape, start, points, before, after, false);
    // A shape given along the curve, other than the clothoid, may be drawn
    // as chords.
    if shape != Shape::Clothoid && shape.between_radii() {
        if let Some(f) = fit_drawn(shape, start, points, before, after, true) {
            if best.as_ref().is_none_or(|b| f.off < b.off) {
                best = Some(f);
            }
        }
    }
    best
}

/// [`fit`] with the piece's points on the curve, or as the corners of the
/// chords the drawing draws it with.
fn fit_drawn(shape: Shape, start: DVec2, points: &[DVec2], before: Option<End>, after: After, as_chords: bool) -> Option<Fitted> {
    // The drawing can repeat its stored end a hair after the last corner.
    let points = match points {
        [.., a, b] if as_chords && points.len() > 3 && a.distance(*b) < 1e-6 => &points[..points.len() - 1],
        _ => points,
    };
    let steps = points.len() - 1;
    let total = chords(points);
    if total <= 0.0 {
        return None;
    }
    // The length along the piece to each point.
    let mut along = vec![0.0];
    for w in points.windows(2) {
        along.push(along[along.len() - 1] + w[0].distance(w[1]));
    }
    let side = turning(points).signum();
    let first_heading = { let d = points[1] - points[0]; d.y.atan2(d.x) };
    let k_end_guess = side * 2.0 * {
        let a = points[points.len() - 2] - points[points.len() - 3.min(points.len())];
        let b = points[points.len() - 1] - points[points.len() - 2];
        let angle = a.perp_dot(b).atan2(a.dot(b)).abs();
        angle / b.length().max(1e-9)
    } / 2.0;
    // The ways the shape can sit: the curvature at each end held or free.
    let k0 = before.map(|b| b.curvature);
    let k1 = match after {
        After::Curvature(k) => Some(k),
        After::Reverses => Some(0.0),
        After::Unknown => None,
    };
    let mut tries: Vec<(Option<f64>, Option<f64>)> = vec![(k0, k1)];
    if !shape.between_radii() {
        // Given from a straight: one end must be straight.
        tries = match (k0, k1) {
            (Some(a), Some(b)) if a != 0.0 && b != 0.0 => return None,
            (None, None) => vec![(Some(0.0), None), (None, Some(0.0))],
            (Some(a), None) if a != 0.0 => vec![(Some(a), Some(0.0))],
            (None, Some(b)) if b != 0.0 => vec![(Some(0.0), Some(b))],
            (Some(_), None) => vec![(Some(0.0), None)],
            (None, Some(_)) => vec![(None, Some(0.0))],
            held => vec![held],
        };
    }
    let picks: Vec<usize> = {
        let n = points.len();
        let mut v: Vec<usize> = (0..41).map(|j| j * (n - 1) / 40).collect();
        v.dedup();
        v
    };
    let mut best: Option<Fitted> = None;
    for (k0, k1) in tries {
        let h0 = before.map(|b| b.heading);
        // The free numbers: the length, then the start direction, the start
        // curvature and the end curvature where nothing holds them.
        let mut x = vec![total];
        if h0.is_none() {
            x.push(first_heading);
        }
        if k0.is_none() {
            x.push(0.0);
        }
        if k1.is_none() {
            x.push(k_end_guess);
        }
        let make = |x: &[f64]| -> Option<Transition> {
            let mut i = 1;
            let mut take = |held: Option<f64>| held.unwrap_or_else(|| { i += 1; x[i - 1] });
            let h = take(h0);
            let a = take(k0);
            let b = take(k1);
            Transition::new(shape, x[0], a, b, [start.x, start.y], h).ok()
        };
        let residual = |x: &[f64], on: &[usize]| -> Option<Vec<f64>> {
            let t = make(x)?;
            if as_chords {
                let corners = chords_of(&t, steps)?;
                return Some(on.iter().flat_map(|&j| [corners[j].x - points[j].x, corners[j].y - points[j].y]).collect());
            }
            let scale = t.arc_length() / total;
            let mut r = Vec::with_capacity(on.len() * 2);
            let last = points.len() - 1;
            for &j in on {
                // The ends are held to the transition's ends; a point
                // between is measured square to the transition.
                let mut s = along[j] * scale;
                let mut place = t.at(s);
                if j != 0 && j != last {
                    for _ in 0..3 {
                        let d = (points[j].x - place.point[0]) * place.heading.cos() + (points[j].y - place.point[1]) * place.heading.sin();
                        s = (s + d).clamp(0.0, t.arc_length());
                        place = t.at(s);
                    }
                }
                r.push(place.point[0] - points[j].x);
                r.push(place.point[1] - points[j].y);
            }
            Some(r)
        };
        let Some(x) = least_squares(x, |x| residual(x, &picks)) else { continue };
        let Some(t) = make(&x) else { continue };
        let all: Vec<usize> = (0..points.len()).collect();
        let Some(r) = residual(&x, &all) else { continue };
        let off = r.chunks(2).map(|c| c[0].hypot(c[1])).fold(0.0, f64::max);
        let chords_off = as_chords.then(|| {
            let ds = t.arc_length() / steps as f64;
            (0..=steps).map(|j| DVec2::from(t.at(j as f64 * ds).point).distance(points[j])).fold(0.0, f64::max)
        });
        if best.as_ref().is_none_or(|b| off < b.off) {
            best = Some(Fitted { transition: t, off, chords_off });
        }
    }
    best
}

/// Levenberg-Marquardt on a few numbers: the `x` that makes `residual`
/// smallest in the sum of squares.
fn least_squares(mut x: Vec<f64>, residual: impl Fn(&[f64]) -> Option<Vec<f64>>) -> Option<Vec<f64>> {
    let cost = |r: &[f64]| r.iter().map(|v| v * v).sum::<f64>();
    let mut r = residual(&x)?;
    let mut lambda = 1e-3;
    let n = x.len();
    for _ in 0..60 {
        // The slope of each residual against each number, both ways.
        let mut jac = vec![vec![0.0; n]; r.len()];
        for k in 0..n {
            let h = 1e-7 * x[k].abs().max(if k == 0 { 1.0 } else { 1e-3 });
            let mut up = x.clone();
            up[k] += h;
            let mut down = x.clone();
            down[k] -= h;
            let (Some(a), Some(b)) = (residual(&up), residual(&down)) else { return Some(x) };
            for (row, (pa, pb)) in jac.iter_mut().zip(a.iter().zip(&b)) {
                row[k] = (pa - pb) / (2.0 * h);
            }
        }
        let mut normal = vec![vec![0.0; n]; n];
        let mut rhs = vec![0.0; n];
        for (row, ri) in jac.iter().zip(&r) {
            for a in 0..n {
                rhs[a] -= row[a] * ri;
                for b in 0..n {
                    normal[a][b] += row[a] * row[b];
                }
            }
        }
        let mut improved = false;
        for _ in 0..10 {
            let mut m = normal.clone();
            for (a, row) in m.iter_mut().enumerate() {
                row[a] *= 1.0 + lambda;
            }
            let Some(step) = solve(m, rhs.clone()) else { lambda *= 10.0; continue };
            let trial: Vec<f64> = x.iter().zip(&step).map(|(v, s)| v + s).collect();
            if let Some(rt) = residual(&trial) {
                if cost(&rt) < cost(&r) {
                    let small = step.iter().zip(&x).all(|(s, v)| s.abs() <= 1e-13 * v.abs().max(1e-3));
                    x = trial;
                    r = rt;
                    lambda = (lambda / 10.0).max(1e-12);
                    improved = true;
                    if small {
                        return Some(x);
                    }
                    break;
                }
            }
            lambda *= 10.0;
        }
        if !improved || cost(&r) < 1e-20 {
            break;
        }
    }
    Some(x)
}

/// `m x = b` by elimination with the largest pivot.
fn solve(mut m: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for c in 0..n {
        let pivot = (c..n).max_by(|&i, &j| m[i][c].abs().total_cmp(&m[j][c].abs()))?;
        if m[pivot][c].abs() < 1e-300 {
            return None;
        }
        m.swap(c, pivot);
        b.swap(c, pivot);
        for r in c + 1..n {
            let f = m[r][c] / m[c][c];
            for k in c..n {
                m[r][k] -= f * m[c][k];
            }
            b[r] -= f * b[c];
        }
    }
    let mut x = vec![0.0; n];
    for c in (0..n).rev() {
        x[c] = (b[c] - (c + 1..n).map(|k| m[c][k] * x[k]).sum::<f64>()) / m[c][c];
    }
    Some(x)
}

/// The start chainage and the equations as the report counts them (from
/// the start, along the alignment), and how much a profile's stations move
/// to count from that start chainage.
fn chainages(parts: &AlignmentParts) -> (f64, Vec<StationEquation>, f64) {
    let mut start = parts.start;
    let mut equations: Vec<StationEquation> = parts
        .equations
        .iter()
        .map(|&(raw, ahead, direction)| StationEquation { along: raw - parts.start, ahead, increasing: direction > 0.0 })
        .collect();
    if let Some(first) = equations.first().copied() {
        if first.increasing && first.along <= START_EQUATION_WITHIN {
            start = first.ahead - first.along;
            equations.remove(0);
        }
    }
    (start, equations, start - parts.start)
}

/// The solved pieces as lines, arcs and spirals.
fn elements(parts: &AlignmentParts) -> Result<Vec<Element>, String> {
    let p = |v: DVec2| [v.x, v.y];
    let mut out = Vec::with_capacity(parts.pieces.len());
    // Each piece starts where the one before it ends. The solved pieces can
    // miss each other by a few hundredths of a millimetre, and a compound
    // curve's radius, worked out from its two ends, is far more sensitive
    // to that than the places along it are.
    let mut join: Option<DVec2> = None;
    for (i, (kind, curvature, points)) in parts.pieces.iter().enumerate() {
        let (a, b) = (join.unwrap_or(points[0]), points[points.len() - 1]);
        join = Some(b);
        out.push(match kind {
            Piece::Line => Element::Line(p(a), p(b)),
            Piece::Curve => {
                let (centre, clockwise) = arc(a, points, *curvature).ok_or_else(|| crate::tf!("The curve {} of the alignment could not be read.", i + 1).into_owned())?;
                Element::Arc { start: p(a), end: p(b), centre: p(centre), clockwise }
            }
            Piece::Spiral => Element::Spiral { length: spiral_length(parts, i), start: p(a), end: p(b) },
        });
    }
    Ok(out)
}

/// The centre of a solved curve and whether it turns clockwise. The radius
/// is the one the curve was solved with; the side is where its points lie.
fn arc(a: DVec2, points: &[DVec2], curvature: f64) -> Option<(DVec2, bool)> {
    let b = points[points.len() - 1];
    let through = circumcentre(a, points[points.len() / 2], b)?;
    let clockwise = (a - through).perp_dot(points[1] - a) < 0.0;
    if curvature == 0.0 || !curvature.is_finite() {
        return Some((through, clockwise));
    }
    // The centre from the solved radius: on the chord's square, on the side
    // the three points put it.
    let radius = 1.0 / curvature.abs();
    let (middle, half) = ((a + b) / 2.0, a.distance(b) / 2.0);
    let normal = (b - a).perp().normalize_or_zero();
    let rise = (radius * radius - half * half).max(0.0).sqrt();
    let side = if (through - middle).dot(normal) >= 0.0 { 1.0 } else { -1.0 };
    Some((middle + normal * rise * side, clockwise))
}

/// The centre of the circle through three points; none when they are in line.
fn circumcentre(a: DVec2, b: DVec2, c: DVec2) -> Option<DVec2> {
    let (u, v) = (b - a, c - a);
    let d = 2.0 * u.perp_dot(v);
    (d.abs() > 1e-12).then(|| a + (u.perp() * v.length_squared() - v.perp() * u.length_squared()) / d)
}

/// The length of the spiral `i`, between a line and a curve: a clothoid
/// turns through its length over twice the radius it reaches. Elsewhere,
/// the length of its solved points (and the corner step then refuses it).
fn spiral_length(parts: &AlignmentParts, i: usize) -> f64 {
    let chords: f64 = parts.pieces[i].2.windows(2).map(|w| w[0].distance(w[1])).sum();
    let neighbour = |j: Option<usize>| j.and_then(|j| parts.pieces.get(j));
    let (before, after) = (neighbour(i.checked_sub(1)), neighbour(Some(i + 1)));
    let (line, curve) = match (before, after) {
        (Some(l), Some(c)) if l.0 == Piece::Line && c.0 == Piece::Curve => (l, c),
        (Some(c), Some(l)) if l.0 == Piece::Line && c.0 == Piece::Curve => (l, c),
        _ => return chords,
    };
    let Some((centre, _)) = arc(curve.2[0], &curve.2, curve.1) else { return chords };
    let spiral = &parts.pieces[i].2;
    // Where the spiral meets the curve, and the curve's direction there.
    let join = if curve.2[0].distance(spiral[spiral.len() - 1]) < curve.2[curve.2.len() - 1].distance(spiral[spiral.len() - 1]) { spiral[spiral.len() - 1] } else { spiral[0] };
    let line_direction = (line.2[line.2.len() - 1] - line.2[0]).normalize_or_zero();
    let curve_direction = (join - centre).perp().normalize_or_zero();
    // The angle between the two directions, whichever way either runs.
    let turn = line_direction.perp_dot(curve_direction).abs().atan2(line_direction.dot(curve_direction).abs());
    2.0 * join.distance(centre) * turn
}

/// The layout (design) profile records of the alignment `handle`.
fn layout_records(document: &document::Document, handle: u64) -> impl Iterator<Item = &document::classes::arch::ArchEntityData> {
    document.entities().filter_map(arch).filter(move |a| {
        a.dxf_name == "AECC_PROFILE" && a.decode().handles.contains(&handle) && a.profile_header().map(|h| h.form()) == Some(ProfileForm::Design) && a.profile_pvis().len() >= 2
    })
}

/// The names of the layout profiles of the alignment `handle`, without
/// reading the alignment (for a list to choose from).
pub fn layout_profile_names(document: &document::Document, handle: u64) -> Vec<String> {
    let mut names: Vec<String> = layout_records(document, handle).map(|a| a.profile_name().unwrap_or_default()).collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

/// The layout profiles of the alignment `handle`, their stations moved by
/// `shift` to count as the report counts them.
fn profiles(document: &document::Document, handle: u64, shift: f64, notes: &mut Vec<String>) -> Vec<Profile> {
    let mut out: Vec<Profile> = Vec::new();
    for a in layout_records(document, handle) {
        let name = a.profile_name().unwrap_or_default();
        let pvis: Vec<[f64; 2]> = a.profile_pvis().iter().map(|p| [p.point.x + shift, p.point.y]).collect();
        let lengths: Vec<f64> = a.profile_pvis().iter().map(|p| p.curve_length).collect();
        let curves = match a.profile_vertical_curves().filter(|c| c.len() + 2 == pvis.len()) {
            Some(curves) => curves.iter().enumerate().map(|(j, c)| crest(*c, &pvis, j)).collect::<Vec<_>>(),
            None => {
                notes.push(crate::tf!("Profile {}: its vertical curves are read as symmetric parabolas of their length.", name).into_owned());
                (1..pvis.len() - 1).map(|j| if lengths[j] > 0.0 { Some(Crest::Length(lengths[j])) } else { Some(Crest::None) }).collect()
            }
        };
        let curves = curves
            .into_iter()
            .enumerate()
            .map(|(j, c)| {
                c.unwrap_or_else(|| {
                    notes.push(crate::tf!("Profile {}: the vertical curve at PVI {} is read as a symmetric parabola of its length.", name, j + 2).into_owned());
                    if lengths[j + 1] > 0.0 { Crest::Length(lengths[j + 1]) } else { Crest::None }
                })
            })
            .collect();
        out.push(Profile { name, pvis, curves });
    }
    out.sort_by_key(|p| p.name.to_lowercase());
    out
}

/// The vertical curve at inner PVI `j` as the report takes it; none for a
/// curve through a point, which the report does not work out.
fn crest(curve: VerticalCurve, pvis: &[[f64; 2]], j: usize) -> Option<Crest> {
    let grade = |k: usize| (pvis[k + 1][1] - pvis[k][1]) / (pvis[k + 1][0] - pvis[k][0]);
    let (g1, g2) = (grade(j), grade(j + 1));
    let sine = |g: f64| g / (1.0 + g * g).sqrt();
    Some(match curve {
        VerticalCurve::None => Crest::None,
        VerticalCurve::Parabola(length) => Crest::Length(length),
        VerticalCurve::Asymmetric { before, after } => Crest::Asymmetric { before, after },
        VerticalCurve::Circular(radius) => Crest::Circular(radius),
        // K is the length per percent of grade change.
        VerticalCurve::ParabolaK(k) => Crest::Length(k * (g2 - g1).abs() * 100.0),
        // A parabola's radius is its length over the change of grade.
        VerticalCurve::ParabolaRadius(radius) => Crest::Length(radius * (g2 - g1).abs()),
        VerticalCurve::CircularLength(length) => {
            let turn = (sine(g2) - sine(g1)).abs();
            if turn <= 0.0 {
                return None;
            }
            Crest::Circular(length / turn)
        }
        _ => return None,
    })
}

/// The largest distance from the drawing's solved points to the report's
/// geometry: both ends, and every point of every piece, which on a spiral
/// also shows a spiral that is not a clothoid.
fn difference(alignment: &Alignment, parts: &AlignmentParts) -> Result<f64, String> {
    let built = super::horizontal::build(alignment).map_err(|why| crate::tf!("The alignment cannot be reported: {}.", why).into_owned())?;
    let (Some(first), Some(last)) = (parts.pieces.first(), parts.pieces.last()) else { return Ok(0.0) };
    let (a, b) = (first.2[0], last.2[last.2.len() - 1]);
    let mut largest = a.distance(DVec2::from(built.start)).max(b.distance(DVec2::from(built.end)));
    for (_, _, points) in &parts.pieces {
        for p in points {
            let at = built.chainage_of(p.x, p.y).map_err(|why| why.to_string())?;
            largest = largest.max(at.distance);
        }
    }
    Ok(largest)
}

#[cfg(test)]
#[path = "from_drawing_tests.rs"]
mod tests;
