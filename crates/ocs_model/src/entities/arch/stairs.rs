//! The steps of a stair, from the line people walk along it.

use super::Frame;
use document::classes::aec::{AecRecord, AecValue};
use document::classes::ToolsetEntity;
use glam::DVec2;

/// Where a stair runs: straight along a flight, or round a corner.
enum Run {
    Flight { from: DVec2, to: DVec2 },
    Corner { centre: DVec2, start: DVec2, sweep: f64 },
}

impl Run {
    fn length(&self) -> f64 {
        match self {
            Self::Flight { from, to } => from.distance(*to),
            Self::Corner { centre, start, sweep } => centre.distance(*start) * sweep.abs(),
        }
    }

    /// The point `s` along it, and the way it goes there.
    fn at(&self, s: f64) -> (DVec2, DVec2) {
        match self {
            Self::Flight { from, to } => {
                let along = (*to - *from).normalize_or_zero();
                (*from + along * s, along)
            }
            Self::Corner { centre, start, sweep } => {
                let arm = *start - *centre;
                let arm = DVec2::from_angle(s / arm.length() * sweep.signum()).rotate(arm);
                (*centre + arm, arm.perp().normalize_or_zero() * sweep.signum())
            }
        }
    }
}

/// A line of one side, and where along it something is: the corner before,
/// and the share of the way to the next.
type Side = Vec<DVec2>;

fn meet(side: &Side, from: DVec2, way: DVec2) -> Option<(f64, DVec2)> {
    let mut best: Option<(f64, f64, DVec2)> = None;
    for (i, ends) in side.windows(2).enumerate() {
        let along = ends[1] - ends[0];
        let cross = way.perp_dot(along);
        if cross.abs() <= 1e-12 * way.length() * along.length() || along == DVec2::ZERO {
            continue;
        }
        let gap = ends[0] - from;
        let (t, share) = (gap.perp_dot(along) / cross, gap.perp_dot(way) / cross);
        if t >= 0.0 && (-1e-9..=1.0 + 1e-9).contains(&share) && best.is_none_or(|(least, ..)| t < least) {
            best = Some((t, i as f64 + share.clamp(0.0, 1.0), from + way * t));
        }
    }
    best.map(|(_, place, point)| (place, point))
}

/// The corners of `side` between two places on it.
fn between(side: &Side, from: f64, to: f64) -> impl DoubleEndedIterator<Item = DVec2> + '_ {
    side.iter().enumerate().filter(move |(i, _)| (*i as f64) > from && (*i as f64) < to).map(|(_, p)| *p)
}

pub(super) struct Steps {
    pub(super) frame: Frame,
    /// The outline of each step, from below upwards.
    pub(super) steps: Vec<Vec<DVec2>>,
    /// The line of the last riser, when the stair ends on one.
    pub(super) last: Option<[DVec2; 2]>,
    pub(super) riser: f64,
    pub(super) tread: f64,
    /// Of a tread and of a riser, 0 when the stair has none.
    pub(super) thickness: [f64; 2],
    /// How far a tread stands out over the riser under it.
    pub(super) nosing: f64,
}

impl Steps {
    /// The line of each riser, from below upwards.
    pub(super) fn risers(&self) -> impl Iterator<Item = [DVec2; 2]> + '_ {
        // A step begins and ends with its left and its right end in front.
        self.steps.iter().filter_map(|step| Some([*step.first()?, *step.last()?])).chain(self.last)
    }

    /// `None` for a stair of parts that are not understood: round flights,
    /// landings, other kinds of corners.
    pub(super) fn read(data: &ToolsetEntity) -> Option<Self> {
        let record = data.native_record().ok()?;
        let body = record.body()?;
        let sizes = held(body.object("calculator")?);
        let (riser, tread) = (sizes.real("riser")?, sizes.real("tread")?);
        let parts: Vec<&AecRecord> = body.items("components").map(held).collect();
        let pair = |part: &AecRecord, name: &str| {
            part.fields.iter().find(|field| field.name == name).and_then(|field| match &field.value {
                AecValue::Pair(p) => Some(DVec2::new(p.x, p.y)),
                _ => None,
            })
        };
        let flight = |k: usize| {
            let part = parts.get(k).filter(|part| part.class_name == "AecImpStairFlightLinear")?;
            Some((pair(part, "from")?, pair(part, "to")?))
        };
        let (mut runs, mut left, mut right) = (Vec::new(), Side::new(), Side::new());
        for (k, part) in parts.iter().enumerate() {
            if let Some((from, to)) = flight(k) {
                let out = (to - from).try_normalize()?.perp();
                left.extend([from + out * part.real("start_left")?, to + out * part.real("end_left")?]);
                right.extend([from - out * part.real("start_right")?, to - out * part.real("end_right")?]);
                runs.push(Run::Flight { from, to });
                continue;
            }
            if part.class_name != "AecImpStairTurn" || part.integer("turn_type")? != 0 {
                return None;
            }
            let (before, after) = (flight(k.checked_sub(1)?)?, flight(k + 1)?);
            let (come, go) = ((before.1 - before.0).try_normalize()?, (after.1 - after.0).try_normalize()?);
            let sweep = come.angle_to(go);
            let (wide_left, wide_right) = (part.real("left")?, part.real("right")?);
            let radius = if sweep > 0.0 { wide_left } else { wide_right };
            let centre = before.1 + come.perp() * radius * sweep.signum();
            let end = centre - go.perp() * radius * sweep.signum();
            if end.distance(after.0) > 1e-6 * (wide_left + wide_right) {
                return None;
            }
            // The two sides run on until they meet.
            let corner = pair(part, "corner")?;
            let miter = (come.perp() + go.perp()) / (1.0 + come.dot(go));
            left.push(corner + miter * wide_left);
            right.push(corner - miter * wide_right);
            runs.push(Run::Corner { centre, start: before.1, sweep });
        }
        let turns: Vec<f64> = body
            .all("turn")
            .filter_map(|value| if let AecValue::Real(turn) = value { Some(*turn) } else { None })
            .collect();
        let ends_on_tread = body.integer("ends_on_tread")? != 0;
        let count = turns.len().checked_sub(usize::from(!ends_on_tread))?;
        let total: f64 = runs.iter().map(Run::length).sum();
        if count == 0 || tread.is_nan() || tread <= 0.0 || (total - tread * count as f64).abs() > 1e-6 * total {
            return None;
        }
        let at = |mut s: f64| {
            for run in &runs {
                if s <= run.length() {
                    return Some(run.at(s));
                }
                s -= run.length();
            }
            runs.last().map(|run| run.at(run.length()))
        };
        let mut lines = Vec::new();
        for i in 0..=count {
            let (point, along) = at(tread * i as f64)?;
            let out = DVec2::from_angle(turns.get(i).copied().unwrap_or(0.0)).rotate(along.perp());
            // The first and the last cross the very ends of the sides.
            let point = if i == count { point - along * total * 1e-9 } else { point + along * total * 1e-9 };
            lines.push((meet(&left, point, out)?, meet(&right, point, -out)?));
        }
        /// Where a line across the steps meets the left and the right side:
        /// how far along each, and the point.
        type Across = ((f64, DVec2), (f64, DVec2));
        let outline = |pair: &[Across]| {
            let (((l0, a), (r0, d)), ((l1, b), (r1, c))) = (pair[0], pair[1]);
            let mut ring = vec![a];
            ring.extend(between(&left, l0, l1));
            ring.extend([b, c]);
            ring.extend(between(&right, r0, r1).rev());
            ring.push(d);
            ring.dedup_by(|a, b| a.distance(*b) <= 1e-9 * total);
            ring
        };
        Some(Self {
            frame: Frame::read(body)?,
            steps: lines.windows(2).map(outline).collect(),
            last: (!ends_on_tread).then(|| lines[count]).map(|((_, a), (_, b))| [a, b]),
            riser,
            tread,
            thickness: [("has_treads", "tread_thickness"), ("has_risers", "riser_thickness")]
                .map(|(has, size)| if sizes.integer(has) == Some(0) { 0.0 } else { sizes.real(size).unwrap_or(0.0) }),
            nosing: sizes.real("nosing").unwrap_or(0.0),
        })
    }
}

/// What a part keeps its sizes in.
fn held(part: &AecRecord) -> &AecRecord {
    part.fields
        .iter()
        .find_map(|field| match &field.value {
            AecValue::Object(inner) | AecValue::Optional(Some(inner)) if inner.class_name.starts_with("AecImpStair") => {
                Some(&**inner)
            }
            _ => None,
        })
        .unwrap_or(part)
}
