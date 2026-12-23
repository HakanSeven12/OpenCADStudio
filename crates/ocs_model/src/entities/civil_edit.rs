//! Edits of an alignment's and a profile's points.
//!
//! The codec writes again only the records it writes itself, and most
//! drawings hold others. A profile's points can be moved in any of them:
//! each is kept as a station and an elevation at the end of one tangent and
//! the start of the next, and nothing else in the record follows from them,
//! so the numbers are replaced where they stand and the rest stays as it is.

use document::classes::arch::ArchEntityData;
use document::classes::civil::{AlignmentElementKind, ProfileForm, VertexCurve};
use document::types::Vector2;
use ocs_corridor::Error;

fn refuse(what: &str) -> Error {
    Error(what.into())
}

/// The bit positions of `pattern` in `data`.
fn places(data: &[u8], pattern: &[u8]) -> Vec<usize> {
    let mut out = Vec::new();
    for shift in 0..8 {
        let at = |i: usize| match shift {
            0 => data[i],
            _ => data[i] << shift | data[i + 1] >> (8 - shift),
        };
        let last = (data.len() + 1).saturating_sub(pattern.len() + usize::from(shift > 0));
        out.extend((0..last).filter(|i| pattern.iter().enumerate().all(|(k, b)| at(i + k) == *b)).map(|i| i * 8 + shift));
    }
    out
}

fn put(data: &mut [u8], at: usize, bytes: &[u8]) {
    let (i, shift) = (at / 8, at % 8);
    for (k, b) in bytes.iter().enumerate() {
        let i = i + k;
        if shift == 0 {
            data[i] = *b;
        } else {
            data[i] = data[i] & !(0xFF >> shift) | b >> shift;
            data[i + 1] = data[i + 1] & (0xFF >> shift) | b << (8 - shift);
        }
    }
}

fn pair(p: Vector2) -> [u8; 16] {
    let mut out = [0; 16];
    out[..8].copy_from_slice(&p.x.to_le_bytes());
    out[8..].copy_from_slice(&p.y.to_le_bytes());
    out
}

/// The points (station, elevation) of a profile whose points can be moved:
/// one drawn, not sampled from a surface. Empty for any other.
pub fn movable_pvis(profile: &ArchEntityData) -> Vec<Vector2> {
    if profile.profile_header().is_none_or(|h| h.form() != ProfileForm::Design) || profile.profile_offset().is_some() {
        return Vec::new();
    }
    profile.profile_pvis().iter().map(|p| p.point).collect()
}

/// `profile` with its point `index` at `to` (station, elevation).
pub fn with_pvi_at(profile: &ArchEntityData, index: usize, to: Vector2) -> Result<ArchEntityData, Error> {
    let points = movable_pvis(profile);
    let from = *points.get(index).ok_or_else(|| refuse("the profile has no such point"))?;
    if !(to.x.is_finite() && to.y.is_finite()) {
        return Err(refuse("the new point is not a number"));
    }
    let ends = index == 0 || index + 1 == points.len();
    if ends && to.x != from.x {
        return Err(refuse("the ends of a profile keep their stations"));
    }
    if !ends && !(points[index - 1].x < to.x && to.x < points[index + 1].x) {
        return Err(refuse("a point stays between the points beside it"));
    }
    let mut out = profile.clone();
    let record = out.raw_dwg_data.as_mut().ok_or_else(|| refuse("the profile's record cannot be read"))?;
    let found = places(record, &pair(from));
    // An end closes one tangent, an inner point joins two.
    if found.len() != if ends { 1 } else { 2 } {
        return Err(refuse("the profile keeps this point in a form that is not edited here"));
    }
    for at in found {
        put(record, at, &pair(to));
    }
    // The curves are worked out from the points: they still have to fit.
    let after = out.profile_pvis();
    let others = |i: usize| i == index || after[i].point == points[i];
    if after.len() != points.len() || after[index].point != to || !(0..points.len()).all(others) {
        return Err(refuse("a vertical curve does not fit there"));
    }
    let room = |w: &[document::classes::civil::Pvi]| {
        let need = (w[0].curve_length + w[1].curve_length) / 2.0;
        // Curves may touch; their lengths are read back with some rounding.
        need <= w[1].point.x - w[0].point.x + 1e-6
    };
    if !after.windows(2).all(room) {
        return Err(refuse("a vertical curve does not fit there"));
    }
    Ok(out)
}

/// The points an alignment's lines meet at, and what it does at each inner
/// one, as the codec's rewrite takes them. `None` for one laid out in
/// another way (arcs that hang from one another, spirals of their own).
pub fn alignment_points(alignment: &ArchEntityData) -> Option<(Vec<Vector2>, Vec<VertexCurve>)> {
    let elements = alignment.alignment_elements()?;
    let mut next = elements.iter().find(|e| e.previous == 0)?;
    let (mut points, mut curves): (Vec<Vector2>, Vec<VertexCurve>) = (Vec::new(), Vec::new());
    let mut fitted = None;
    for step in 0..elements.len() {
        let mut join = |start: Vector2, own: Option<VertexCurve>| {
            match points.last() {
                None => points.push(start),
                Some(at) if at.distance(&start) > 1e-6 => return None,
                Some(_) => {}
            }
            let here = fitted.take();
            if step > 0 {
                // A curve fitted at a point where an arc of its own starts
                // has no name in this form.
                curves.push(match (here, own) {
                    (Some(_), Some(_)) => return None,
                    (one, other) => one.or(other).unwrap_or(VertexCurve::None),
                });
            } else if own.is_some() {
                return None;
            }
            Some(())
        };
        match next.kind {
            AlignmentElementKind::FixedLine { start, end } => {
                join(start, None)?;
                points.push(end);
            }
            AlignmentElementKind::FixedArc { start, mid, end } => {
                join(start, Some(VertexCurve::FixedArc { mid }))?;
                points.push(end);
            }
            AlignmentElementKind::FreeArc { radius } if fitted.is_none() && step > 0 => {
                fitted = Some(VertexCurve::Arc(radius));
            }
            AlignmentElementKind::FreeSpiralCurveSpiral { spiral_in, radius, spiral_out, .. } if fitted.is_none() && step > 0 => {
                fitted = Some(VertexCurve::SpiralCurveSpiral { spiral_in, radius, spiral_out });
            }
            _ => return None,
        }
        if next.next == 0 {
            return (step + 1 == elements.len() && fitted.is_none() && curves.len() + 2 == points.len()).then_some((points, curves));
        }
        next = elements.iter().find(|e| e.id == next.next)?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::classes::civil::{add_alignment, add_alignment_with_curves, add_profile, set_profile_pvis, VerticalCurve};
    use document::entities::ExtendedEntityData;
    use document::{CadDocument, EntityType, Handle};

    fn arch(doc: &CadDocument, h: Handle) -> ArchEntityData {
        let Some(EntityType::Extended(x)) = doc.get_entity(h) else { panic!("the object is in the drawing") };
        let ExtendedEntityData::Arch(data) = &x.data else { panic!("the object reads") };
        data.clone()
    }

    #[test]
    fn a_number_is_replaced_at_any_bit() {
        for before in 0..17 {
            let mut data = vec![0x5A; 40];
            let was = data.clone();
            put(&mut data, before, &pair(Vector2::new(1.5, -2.25)));
            assert_eq!(places(&data, &pair(Vector2::new(1.5, -2.25))), [before]);
            let bit = |d: &[u8], i: usize| d[i / 8] >> (7 - i % 8) & 1;
            assert!((0..320).filter(|i| !(before..before + 128).contains(i)).all(|i| bit(&data, i) == bit(&was, i)));
        }
        // At the very end, and in less than a number.
        let data = pair(Vector2::new(1.0, 2.0));
        assert_eq!(places(&data, &data), [0]);
        assert_eq!(places(&data[1..], &data), [0usize; 0]);
    }

    /// The record is the one the codec's own writer gives for the points.
    #[test]
    fn a_moved_pvi_gives_the_record_the_codec_writes() {
        let mut doc = CadDocument::new();
        let road = add_alignment(&mut doc, "Road", &[Vector2::new(0.0, 0.0), Vector2::new(300.0, 0.0)], None).unwrap();
        let points = [(0.0, 50.0), (100.0, 53.0), (200.0, 51.0), (300.0, 55.0)].map(|(x, y)| Vector2::new(x, y));
        let grade = add_profile(&mut doc, road, "Grade", &points, &[40.0, 30.0], None).unwrap();
        for (index, to) in [(1, Vector2::new(110.25, 54.5)), (0, Vector2::new(0.0, 48.0)), (3, Vector2::new(300.0, 56.0))] {
            let ours = with_pvi_at(&arch(&doc, grade), index, to).unwrap();
            let mut codec = doc.clone();
            let mut moved = points;
            moved[index] = to;
            set_profile_pvis(&mut codec, grade, &moved, &[VerticalCurve::Parabola(40.0), VerticalCurve::Parabola(30.0)]).unwrap();
            assert_eq!(ours.raw_dwg_data, arch(&codec, grade).raw_dwg_data, "point {index}");
        }
    }

    #[test]
    fn a_pvi_that_does_not_fit_is_refused() {
        let mut doc = CadDocument::new();
        let road = add_alignment(&mut doc, "Road", &[Vector2::new(0.0, 0.0), Vector2::new(300.0, 0.0)], None).unwrap();
        let points = [(0.0, 50.0), (100.0, 53.0), (200.0, 51.0), (300.0, 55.0)].map(|(x, y)| Vector2::new(x, y));
        let grade = add_profile(&mut doc, road, "Grade", &points, &[40.0, 30.0], None).unwrap();
        let data = arch(&doc, grade);
        let to = |i, x, y| with_pvi_at(&data, i, Vector2::new(x, y));
        assert!(to(0, 5.0, 50.0).is_err(), "an end keeps its station");
        assert!(to(1, 200.0, 50.0).is_err(), "past the next point");
        assert!(to(1, 170.0, 50.0).is_err(), "the curves would overlap");
        assert!(to(1, f64::NAN, 50.0).is_err());
        assert!(to(4, 100.0, 50.0).is_err(), "no such point");
        assert!(with_pvi_at(&arch(&doc, road), 0, Vector2::new(0.0, 0.0)).is_err(), "not a profile");
    }

    /// A curve that reaches the end of the profile, at stations and
    /// elevations that do not round evenly.
    #[test]
    fn a_curve_that_touches_its_neighbour_still_fits() {
        let mut doc = CadDocument::new();
        let road = add_alignment(&mut doc, "Road", &[Vector2::new(0.0, 0.0), Vector2::new(300.0, 0.0)], None).unwrap();
        let points = [(0.0, 807.3), (30.0, 806.1), (221.9855, 811.7), (300.0, 809.9)].map(|(x, y)| Vector2::new(x, y));
        let grade = add_profile(&mut doc, road, "Grade", &points, &[60.0, 60.0], None).unwrap();
        for step in 0..200 {
            let to = Vector2::new(30.0, 806.1 + f64::from(step) * 0.037);
            assert!(with_pvi_at(&arch(&doc, grade), 1, to).is_ok(), "{to:?}");
        }
    }

    #[test]
    fn an_alignment_gives_the_points_it_was_made_from() {
        let mut doc = CadDocument::new();
        let points = [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (250.0, 120.0)].map(|(x, y)| Vector2::new(x, y));
        let curves = [VertexCurve::Arc(40.0), VertexCurve::None];
        let road = add_alignment_with_curves(&mut doc, "Road", &points, &curves, None).unwrap();
        assert_eq!(alignment_points(&arch(&doc, road)), Some((points.to_vec(), curves.to_vec())));
    }
}
