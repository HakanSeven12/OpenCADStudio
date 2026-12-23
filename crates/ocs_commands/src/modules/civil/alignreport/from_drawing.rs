//! A drawing's alignment and its layout profiles as vertices and corners,
//! the way a design file gives them, so the report works out the same
//! geometry for both.
//!
//! The alignment is read as every alignment command reads it
//! ([`point_alignment::alignment_parts`]); its solved lines, curves and
//! spirals are turned into corners by the same step that reads a design
//! file ([`landxml_read::horizontal`]). The report's own geometry is then
//! checked against the drawing's solved points.

use crate::modules::civil::point_alignment::{self, AlignmentParts};
use document::classes::civil::{AlignmentPiece as Piece, ProfileForm, VerticalCurve};
use document::entities::ExtendedEntityData;
use document::EntityType;
use glam::DVec2;
use ocs_survey::alignment_in::{Alignment, Crest, Profile, StationEquation};
use ocs_survey::landxml_read::{self, Element};

/// The alignment as the report takes it, and what should be looked at.
#[derive(Debug)]
pub struct FromDrawing {
    pub alignment: Alignment,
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
    let name = data.alignment_name().unwrap_or_default();
    let mut notes = Vec::new();
    let elements = elements(&parts)?;
    let (vertices, first_arc, corners) = landxml_read::horizontal(&elements).map_err(|why| crate::tf!("The alignment cannot be reported: {}.", why).into_owned())?;
    let (start_chainage, equations, shift) = chainages(&parts);
    let profiles = profiles(document, e.common().handle.value(), shift, &mut notes);
    let alignment = Alignment { name, start_chainage, equations, vertices, first_arc, corners, profiles };
    let largest_difference = difference(&alignment, &parts)?;
    if largest_difference > SAME_PLACE {
        notes.push(crate::tf!("The report's geometry is up to {} m from the drawing's alignment: check the spirals and curves.", format!("{largest_difference:.4}")).into_owned());
    }
    Ok(FromDrawing { alignment, largest_difference, notes })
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
