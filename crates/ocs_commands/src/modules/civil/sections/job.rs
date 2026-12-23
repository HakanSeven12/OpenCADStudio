//! A whole run: the sections at every station, the areas of every pair of
//! surfaces in each, and the volumes between neighbouring sections.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::areas::{between, Areas};
use super::section::{cut, Section, Surface};
use super::stations::Station;
use super::volumes::{step, Step};
use crate::modules::civil::cutfill::alignment::Alignment;

/// Two surfaces compared: fill where the design is above the base.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    pub base: String,
    pub design: String,
}

pub struct Job {
    pub stations: Vec<Station>,
    pub left: f64,
    pub right: f64,
    pub surfaces: Vec<Surface>,
    pub pairs: Vec<Pair>,
    /// Whether the curve correction is made.
    pub curve: bool,
}

/// What a run worked out, for each pair in the job's order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Results {
    pub sections: Vec<Section>,
    /// The areas of each pair, a set per section.
    pub areas: Vec<Vec<Areas>>,
    /// The volumes of each pair, from each section to the next.
    pub steps: Vec<Vec<Step>>,
}

impl Job {
    /// Works the job out along `line`, counting the sections cut in `done`;
    /// stops with an error when `stop` is set.
    pub fn run(&self, line: &dyn Alignment, done: &AtomicUsize, stop: &AtomicBool) -> Result<Results, String> {
        if self.stations.is_empty() {
            return Err(crate::t!("There are no stations to cut sections at.").into_owned());
        }
        for p in &self.pairs {
            for name in [&p.base, &p.design] {
                if !self.surfaces.iter().any(|s| s.name == *name) {
                    return Err(crate::tf!("no surface named \"{}\".", name).into_owned());
                }
            }
        }
        let mut sections = Vec::with_capacity(self.stations.len());
        for s in &self.stations {
            if stop.load(Ordering::Relaxed) {
                return Err(crate::t!("Cancelled.").into_owned());
            }
            sections.push(cut(line, s.chainage, self.left, self.right, &self.surfaces)?);
            done.fetch_add(1, Ordering::Relaxed);
        }
        let mut out = Results { sections, ..Results::default() };
        for p in &self.pairs {
            let areas: Vec<Areas> = out
                .sections
                .iter()
                .map(|s| match (s.line(&p.base), s.line(&p.design)) {
                    (Some(b), Some(d)) => between(b, d, s.left, s.right),
                    _ => Areas::default(),
                })
                .collect();
            let steps = (1..out.sections.len()).map(|k| step(&out.sections[k - 1], &out.sections[k], &areas[k - 1], &areas[k], self.curve)).collect();
            out.areas.push(areas);
            out.steps.push(steps);
        }
        Ok(out)
    }
}
