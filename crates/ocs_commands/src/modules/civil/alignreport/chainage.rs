//! Chainages and the equations that give them.
//!
//! The chainage a surveyor reads is not always the distance along the
//! alignment: at an equation the chainage jumps, and it may then run on
//! downwards. This module keeps the mapping between the distance along the
//! alignment and the chainage on the ground.

use ocs_survey::alignment_in::{Alignment, StationEquation};
use super::round::round_to;

/// A change of chainage part way along an alignment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Equation {
    /// The distance along the alignment where the chainage changes.
    pub along: f64,
    /// The chainage the surveyor reads just before the change.
    pub before: f64,
    /// The chainage the chainages run on from.
    pub after: f64,
    /// True when the chainage runs on upwards from `after`.
    pub increasing: bool,
}

impl Equation {
    /// +1 when the chainage runs on upwards, -1 when it runs on downwards.
    pub fn direction(&self) -> f64 {
        if self.increasing {
            1.0
        } else {
            -1.0
        }
    }
}

/// The chainage of every point along an alignment.
#[derive(Clone, Debug, PartialEq)]
pub struct Chainages {
    /// The chainage at the start of the alignment.
    pub start: f64,
    /// The equations in order along the alignment.
    pub equations: Vec<Equation>,
}

impl Chainages {
    /// Builds the chainages from a start chainage and the equations of a file.
    pub fn new(start: f64, station_equations: &[StationEquation]) -> Self {
        let mut sorted: Vec<&StationEquation> = station_equations.iter().collect();
        sorted.sort_by(|a, b| {
            a.along
                .partial_cmp(&b.along)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut equations: Vec<Equation> = Vec::new();
        let mut previous: Option<(f64, f64)> = None; // (along, chainage) of the last break
        for station in sorted {
            let before = match previous {
                None => start + station.along,
                Some((along, chainage)) => {
                    let direction = if station.increasing { 1.0 } else { -1.0 };
                    chainage + direction * (station.along - along)
                }
            };
            equations.push(Equation {
                along: station.along,
                before,
                after: station.ahead,
                increasing: station.increasing,
            });
            previous = Some((station.along, station.ahead));
        }
        Chainages { start, equations }
    }

    /// The chainages of an alignment.
    pub fn from_alignment(alignment: &Alignment) -> Self {
        Chainages::new(alignment.start_chainage, &alignment.equations)
    }

    /// The chainage the surveyor reads at a distance along the alignment.
    pub fn chainage_at(&self, along: f64) -> f64 {
        match self.equations.iter().rev().find(|e| along >= e.along) {
            Some(equation) => equation.after + equation.direction() * (along - equation.along),
            None => self.start + along,
        }
    }

    /// The chainage the surveyor reads at a profile chainage. A profile counts
    /// its chainages from the start chainage along the alignment, before the
    /// chainage equations, as the drawing keeps them.
    pub fn chainage_of_profile(&self, profile_chainage: f64) -> f64 {
        self.chainage_at(profile_chainage - self.start)
    }

    /// The profile chainage at a distance along the alignment.
    pub fn profile_chainage_at(&self, along: f64) -> f64 {
        self.start + along
    }

    /// The distances along the alignment where a chainage is found. There can
    /// be none, one, or two when the chainage runs on downwards.
    pub fn along_of(&self, chainage: f64) -> Vec<f64> {
        let mut found: Vec<f64> = Vec::new();
        let mut from = 0.0;
        let mut previous: Option<&Equation> = None;
        for equation in &self.equations {
            let (base, direction) = match previous {
                None => (self.start, 1.0),
                Some(p) => (p.after, p.direction()),
            };
            let along = from + direction * (chainage - base);
            if along >= from && along < equation.along {
                found.push(along);
            }
            from = equation.along;
            previous = Some(equation);
        }
        let (base, direction) = match previous {
            None => (self.start, 1.0),
            Some(p) => (p.after, p.direction()),
        };
        let along = from + direction * (chainage - base);
        if along >= from {
            found.push(along);
        }
        found
    }
}

/// Formats a chainage in the plain way, e.g. 1200.000.
pub fn format_chainage(chainage: f64, decimals: usize) -> String {
    super::round::format_number(chainage, decimals)
}

/// Formats a chainage as a station, e.g. 1+200.000.
pub fn format_station(chainage: f64, decimals: usize) -> String {
    let rounded = round_to(chainage, decimals);
    let thousands = (rounded / 1000.0).trunc();
    if thousands < 1.0 {
        return format!("{:.prec$}", rounded, prec = decimals);
    }
    let rest = rounded - thousands * 1000.0;
    // The metres after the plus always take three places: 3+000.000, 2+050.5.
    let width = if decimals == 0 { 3 } else { 4 + decimals };
    format!("{}+{:0width$.prec$}", thousands as i64, rest, width = width, prec = decimals)
}
