//! The final adjustment of all placed point clouds together: what the Adjust
//! Point Clouds window works with. The calculation itself is
//! `ocs_cloud_align::adjust`, which works in metres; everything here that
//! comes from the drawing or goes back to it is in drawing units.

pub mod group;
pub mod pick;
pub mod report;
pub mod run;
pub mod settings;
#[cfg(test)]
mod tests;

use ocs_cloud_align::adjust::{PairState, PairUse};

use run::Outcome;
use settings::Own;

/// What a cloud does in the adjustment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// On its coordinates: it does not move and holds the others.
    Fixed,
    Moves,
    LeftOut,
}

/// What the drawing says of a cloud when the window opens.
#[derive(Clone, Copy, Debug, Default)]
pub struct Known {
    pub georeferenced: bool,
    /// It was fitted onto others, or adjusted, or hangs in a group: its place
    /// is good to some centimetres and not a given one.
    pub placed_by_fit: bool,
}

/// The role proposed for a cloud.
pub fn propose_role(known: Known) -> Role {
    match known {
        Known { georeferenced: false, .. } => Role::LeftOut,
        Known { placed_by_fit: true, .. } => Role::Moves,
        _ => Role::Fixed,
    }
}

/// How much attention something wants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Care {
    /// It takes no part.
    Quiet,
    Good,
    /// To be looked at before it is accepted.
    Look,
    /// It does not agree.
    Bad,
}

/// What is to be said of a pair, the most telling first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PairWord {
    LeftOut,
    /// It does not agree with the others, or with the link of its group.
    Disagrees,
    /// The clouds overlap well and do not fit onto each other.
    ShouldFit,
    /// They hardly overlap: no link.
    NoLink,
    /// Neither cloud hangs on anything fixed.
    HangsLoose,
    /// It fits clearly better so far away, in metres, and was taken there.
    Elsewhere(f64),
    /// It fits about as well at so many places; the nearest was taken.
    Several(usize),
    /// Its overlap leaves a direction free.
    Loose,
    /// A small overlap.
    Weak,
    /// Nothing else checks it.
    Unchecked,
    Good,
}

/// How checked a pair must be before it counts as checked.
const CHECKED: f64 = 0.05;

impl Outcome {
    pub fn pair_word(&self, pair: &PairState) -> PairWord {
        let link = self.fits[pair.fit].outcome.as_ref().ok();
        let weak = self.job.settings.own(Own::WeakOverlap) / 100.0;
        match (pair.role, link) {
            (PairUse::LeftOut, _) => PairWord::LeftOut,
            _ if pair.disagrees => PairWord::Disagrees,
            _ if pair.should_have_fitted => PairWord::ShouldFit,
            (PairUse::NoLink, _) | (_, None) => PairWord::NoLink,
            (PairUse::HangsLoose, _) => PairWord::HangsLoose,
            (_, Some(link)) => match link.better_elsewhere {
                Some(away) => PairWord::Elsewhere(away),
                None if link.places > 1 => PairWord::Several(link.places),
                None if !link.loose.is_empty() => PairWord::Loose,
                None if link.overlap_share < weak => PairWord::Weak,
                None if pair.checked < CHECKED => PairWord::Unchecked,
                None => PairWord::Good,
            },
        }
    }

    /// A pair that another one checks is only pointed out; a doubt that
    /// nothing checks has to be looked at.
    pub fn pair_care(&self, pair: &PairState) -> Care {
        match self.pair_word(pair) {
            PairWord::LeftOut | PairWord::NoLink => Care::Quiet,
            PairWord::Disagrees | PairWord::ShouldFit => Care::Bad,
            PairWord::Good => Care::Good,
            PairWord::Several(_) | PairWord::Loose | PairWord::Weak if pair.checked >= CHECKED => Care::Good,
            _ => Care::Look,
        }
    }

    pub fn station_care(&self, station: usize) -> Care {
        let state = &self.adjusted.stations[station];
        if self.adjusted.suspects.stations.contains(&station) || self.adjusted.suspects.inside.contains(&station) {
            Care::Bad
        } else if !state.held || !state.checked || !state.loose.is_empty() {
            Care::Look
        } else {
            Care::Good
        }
    }

    /// The most attention anything in it wants.
    pub fn care(&self) -> Care {
        let pairs = self.adjusted.pairs.iter().map(|p| self.pair_care(p));
        let stations = (0..self.job.members.len()).map(|s| self.station_care(s));
        let marks = self.adjusted.marks.iter().map(|m| if m.disagrees { Care::Bad } else { Care::Good });
        let loops = self.adjusted.loops.iter().map(|l| if l.disagrees { Care::Bad } else { Care::Good });
        pairs.chain(stations).chain(marks).chain(loops).max().unwrap_or(Care::Good)
    }
}
