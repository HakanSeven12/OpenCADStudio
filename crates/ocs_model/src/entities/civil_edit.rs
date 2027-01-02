//! What an edit of an alignment's or a profile's points gives the codec's
//! writers.

use document::classes::aec::civil::{AlignmentElementKind, ProfileForm, VertexCurve, VerticalCurve};
use document::classes::ToolsetEntity;
use document::types::Vector2;
use ocs_corridor::Error;

fn refuse(what: &str) -> Error {
    Error(what.into())
}

/// The points (station, elevation) of a profile and the curve at each inner
/// one, as the codec's writer takes them.
type Layout = (Vec<Vector2>, Vec<VerticalCurve>);

/// The layout of a profile whose points can be moved: one drawn by tangents
/// with a curve between them, not sampled from a surface nor following
/// another.
fn layout(profile: &ToolsetEntity) -> Option<Layout> {
    let drawn = profile.profile_header().is_some_and(|h| h.form() == ProfileForm::Design) && profile.profile_offset().is_none();
    let points: Vec<Vector2> = drawn.then(|| profile.profile_pvis())?.iter().map(|p| p.point).collect();
    let curves = profile.profile_vertical_curves()?;
    (curves.len() + 2 == points.len()).then_some((points, curves))
}

/// The points (station, elevation) of a profile whose points can be moved.
/// Empty for any other.
pub fn movable_pvis(profile: &ToolsetEntity) -> Vec<Vector2> {
    layout(profile).map(|l| l.0).unwrap_or_default()
}

/// The layout of `profile` with its point `index` at `to` (station,
/// elevation). Whether the curves still fit is the writer's to say.
pub fn with_pvi_at(profile: &ToolsetEntity, index: usize, to: Vector2) -> Result<Layout, Error> {
    let (mut points, curves) = layout(profile).ok_or_else(|| refuse("the profile has no points that can be moved"))?;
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
    points[index] = to;
    Ok((points, curves))
}

/// How many of an alignment's pieces `kind` solves into: a
/// spiral-curve-spiral its arc and each spiral that has a length, every other
/// element one.
pub fn piece_count(kind: &AlignmentElementKind) -> usize {
    match kind {
        AlignmentElementKind::FreeSpiralCurveSpiral { spiral_in, spiral_out, .. } => {
            1 + usize::from(*spiral_in > 0.0) + usize::from(*spiral_out > 0.0)
        }
        _ => 1,
    }
}

/// The points an alignment's lines meet at, and what it does at each inner
/// one, as the codec's rewrite takes them. `None` for one laid out in
/// another way (arcs that hang from one another, spirals of their own).
pub fn alignment_points(alignment: &ToolsetEntity) -> Option<(Vec<Vector2>, Vec<VertexCurve>)> {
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
            // A shape the rewrite can't lay out is refused by it, with the reason.
            AlignmentElementKind::FreeSpiralCurveSpiral { spiral_in, radius, spiral_out, shape } if fitted.is_none() && step > 0 => {
                fitted = Some(VertexCurve::Transitions { spiral_in, radius, spiral_out, shape });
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
    use document::classes::aec::civil::{add_alignment, add_alignment_with_curves, add_profile, set_profile_pvis};
    use document::entities::ExtendedEntityData;
    use document::{CadDocument, EntityType, Handle};

    fn arch(doc: &CadDocument, h: Handle) -> ToolsetEntity {
        let Some(EntityType::Extended(x)) = doc.get_entity(h) else { panic!("the object is in the drawing") };
        let ExtendedEntityData::Civil(data) = &x.data else { panic!("the object reads") };
        data.clone()
    }

    fn road_with(points: [(f64, f64); 4], lengths: [f64; 2]) -> (CadDocument, Handle, Handle) {
        let mut doc = CadDocument::new();
        let road = add_alignment(&mut doc, "Road", &[Vector2::new(0.0, 0.0), Vector2::new(300.0, 0.0)], None).unwrap();
        let grade = add_profile(&mut doc, road, "Grade", &points.map(|(x, y)| Vector2::new(x, y)), &lengths, None).unwrap();
        (doc, road, grade)
    }

    /// Moves the point and writes it, as EDITPROFILEGEOMETRY does.
    fn moved(doc: &CadDocument, profile: Handle, index: usize, to: Vector2) -> Result<Vec<Vector2>, String> {
        let (points, curves) = with_pvi_at(&arch(doc, profile), index, to).map_err(|e| e.to_string())?;
        let mut doc = doc.clone();
        set_profile_pvis(&mut doc, profile, &points, &curves).map_err(|e| e.to_string())?;
        assert_eq!(arch(&doc, profile).profile_vertical_curves().unwrap(), curves);
        Ok(movable_pvis(&arch(&doc, profile)))
    }

    #[test]
    fn a_moved_pvi_leaves_the_rest_of_the_profile() {
        let points = [(0.0, 50.0), (100.0, 53.0), (200.0, 51.0), (300.0, 55.0)];
        let (doc, _, grade) = road_with(points, [40.0, 30.0]);
        for (index, to) in [(1, Vector2::new(110.25, 54.5)), (0, Vector2::new(0.0, 48.0)), (3, Vector2::new(300.0, 56.0))] {
            let mut want = points.map(|(x, y)| Vector2::new(x, y));
            want[index] = to;
            assert_eq!(moved(&doc, grade, index, to).unwrap(), want, "point {index}");
        }
    }

    #[test]
    fn a_pvi_that_does_not_fit_is_refused() {
        let (doc, road, grade) = road_with([(0.0, 50.0), (100.0, 53.0), (200.0, 51.0), (300.0, 55.0)], [40.0, 30.0]);
        let to = |i, x, y| moved(&doc, grade, i, Vector2::new(x, y));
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
        let (doc, _, grade) = road_with([(0.0, 807.3), (30.0, 806.1), (221.9855, 811.7), (300.0, 809.9)], [60.0, 60.0]);
        for step in 0..200 {
            let to = Vector2::new(30.0, 806.1 + f64::from(step) * 0.037);
            assert_eq!(moved(&doc, grade, 1, to).map(|p| p[1]), Ok(to));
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

    /// Spirals of another shape than the clothoid, and on one side only, are
    /// kept, and each element gets as many pieces as it solved into.
    #[test]
    fn an_alignment_keeps_the_shape_and_the_side_of_its_spirals() {
        use document::classes::aec::civil::SpiralShape;
        let points = [(0.0, 0.0), (400.0, 0.0), (750.0, 190.0)].map(|(x, y)| Vector2::new(x, y));
        for shape in [SpiralShape::Clothoid, SpiralShape::Bloss] {
            for (spiral_in, spiral_out) in [(60.0, 40.0), (60.0, 0.0), (0.0, 40.0)] {
                let curves = [VertexCurve::Transitions { spiral_in, radius: 300.0, spiral_out, shape }];
                let mut doc = CadDocument::new();
                let road = add_alignment_with_curves(&mut doc, "Road", &points, &curves, None).unwrap();
                let road = arch(&doc, road);
                assert_eq!(alignment_points(&road), Some((points.to_vec(), curves.to_vec())));
                let counted: usize = road.alignment_elements().unwrap().iter().map(|e| piece_count(&e.kind)).sum();
                assert_eq!(counted, road.alignment_pieces().len(), "{shape:?} {spiral_in} {spiral_out}");
            }
        }
    }
}
