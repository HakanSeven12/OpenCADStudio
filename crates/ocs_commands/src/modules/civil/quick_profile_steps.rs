//! QUICKPROFILE across an alignment: a cross section square to it at a
//! chainage, a typed width to the left and to the right, stepped along it
//! by an interval. The alignment is read as every alignment command reads
//! it ([`RoadLine`]: station equations, arcs and spirals), and the line is
//! the one the cross section command cuts ([`sections::section::cut`]).
//! Nothing is written to the drawing.
//!
//! [`sections::section::cut`]: super::sections::section::cut

use super::cutfill::alignment::Alignment;
use super::point_alignment::RoadLine;
use super::quick_profile::{section, Section};
use document::entities::ExtendedEntityData;
use document::{EntityType, Handle};

/// Steps closer than this are one.
const MILLIMETRE: f64 = 1e-3;
/// The alignment turns by more than this (radians) across a point: a kink.
const KINK: f64 = 1e-4;

/// Where a cross section stands on its alignment.
#[derive(Debug, Clone, PartialEq)]
pub struct Across {
    pub alignment: Handle,
    pub name: String,
    /// Raw chainage, before the station equations.
    pub chainage: f64,
    /// The station shown there.
    pub station: f64,
    pub left: f64,
    pub right: f64,
    /// The alignment turns at a kink here: the section is square to the
    /// line ahead.
    pub kink: bool,
}

/// Alignment `alignment` of `doc` as a road line, with its name.
pub fn road(doc: &document::Document, alignment: Handle) -> Option<(RoadLine, String)> {
    let e = doc.get_entity(alignment)?;
    let EntityType::Extended(x) = e else { return None };
    let ExtendedEntityData::Civil(data) = &x.data else { return None };
    (data.dxf_name == "AECC_ALIGNMENT").then_some(())?;
    Some((RoadLine::of(e)?, data.alignment_name().unwrap_or_default()))
}

/// The chainages a section steps to along `road`: where the station shown
/// is a whole number of `interval`s, and both ends, rising.
pub fn steps(road: &RoadLine, interval: f64) -> Vec<f64> {
    let (start, end) = (road.start(), road.end());
    let mut all: Vec<f64> = road.round_chainages(interval).into_iter().filter(|c| *c > start - 1e-9 && *c < end + 1e-9).collect();
    // A part of the alignment that is not drawn has no sections: its ends
    // are steps instead.
    let ends = road.undrawn_ends();
    if !ends.is_empty() {
        all.retain(|c| !road.undrawn_at(*c));
        all.extend(ends.into_iter().filter(|c| *c >= start && *c <= end));
    }
    all.push(start);
    all.push(end);
    all.sort_by(f64::total_cmp);
    all.dedup_by(|b, a| *b - *a < MILLIMETRE);
    // An end is where it is, not a round station a hair from it.
    if let Some(first) = all.first_mut() {
        *first = start;
    }
    if let Some(last) = all.last_mut() {
        *last = end;
    }
    all
}

/// The step after (`forward`) or before chainage `at`; none past the ends.
pub fn step(steps: &[f64], at: f64, forward: bool) -> Option<f64> {
    if forward {
        steps.iter().copied().find(|c| *c > at + MILLIMETRE)
    } else {
        steps.iter().rev().copied().find(|c| *c < at - MILLIMETRE)
    }
}

/// The step nearest chainage `at`.
pub fn nearest(steps: &[f64], at: f64) -> Option<f64> {
    steps.iter().copied().min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()))
}

/// The cross section of `doc` square to `alignment` at raw `chainage`,
/// `left` and `right` wide: chainage 0 of the section at its left end, so
/// an offset is its chainage less `left`. At a kink it is square to the
/// line ahead. It is not one Keep makes profiles of.
pub fn across(doc: &document::Document, alignment: Handle, chainage: f64, left: f64, right: f64) -> Result<Section, String> {
    let (road, name) = road(doc, alignment).ok_or_else(|| crate::tr!("quick-profile", "not-alignment"))?;
    // Ahead of a kink: a hair along, where the line ahead has begun.
    let ahead = (chainage + 1e-7).min(road.end());
    let cut = super::sections::section::cut(&Ahead { road: &road, at: chainage, ahead }, chainage, left, right, &[])?;
    let turn = |a: f64, b: f64| -> Option<f64> {
        let (p, q) = (road.at(a)?.direction, road.at(b)?.direction);
        Some((p[0] * q[1] - p[1] * q[0]).atan2(p[0] * q[0] + p[1] * q[1]).abs())
    };
    let kink = chainage > road.start() + 1e-6 && chainage < road.end() - 1e-6 && turn(chainage - 1e-7, chainage + 1e-7).is_some_and(|t| t > KINK);
    let mut s = section(doc, &cut.ends, Some(alignment));
    s.alignment = None;
    s.across = Some(Across { alignment, name, chainage, station: road.shown(chainage), left, right, kink });
    Ok(s)
}

/// `road` with its direction at `at` taken a hair ahead: square to the
/// line ahead at a kink.
struct Ahead<'a> {
    road: &'a RoadLine,
    at: f64,
    ahead: f64,
}

impl Alignment for Ahead<'_> {
    fn start(&self) -> f64 {
        self.road.start()
    }
    fn end(&self) -> f64 {
        self.road.end()
    }
    fn at(&self, chainage: f64) -> Option<super::cutfill::alignment::RoadPoint> {
        let mut p = self.road.at(chainage)?;
        if chainage == self.at {
            p.direction = self.road.at(self.ahead)?.direction;
        }
        Some(p)
    }
}
