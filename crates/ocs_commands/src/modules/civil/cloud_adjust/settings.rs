//! The numbers of the adjustment, shown in the window with their units. The
//! fit of a pair uses those of the Align Point Cloud window, some with other
//! values to start with: the clouds are near their places already.

use ocs_cloud_align::adjust::AdjustOptions;

use crate::modules::civil::cloud_align::settings::{Choices, MOST_STEPS, Setting as FitSetting, Settings as FitSettings, Unit};

/// Settings of the fit that the adjustment does not use: nothing is picked.
pub const NOT_USED: &[FitSetting] = &[FitSetting::PickAccuracy];

/// The settings of the adjustment itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Own {
    /// A pair, or a target, that misses by less does not disagree.
    Disagrees,
    /// The same for a link inside a group.
    GroupDisagrees,
    /// Nor when it misses by less than so many times its accuracy.
    DisagreesTimes,
    /// The best a link between two clouds can be known.
    LeastLink,
    TargetAccuracy,
    /// Below this overlap a pair is called weak.
    WeakOverlap,
    /// From this share near each other on, two clouds should fit.
    OverlapsWell,
    /// The search of a pair that finds nothing close by.
    WideStart,
    WideStep,
    OverlapSample,
    Rounds,
}

/// Every setting with its unit and the value it starts with, in the order the
/// window shows them.
pub const OWN: &[(Own, Unit, f64)] = &[
    (Own::Disagrees, Unit::Metres, 0.005),
    (Own::GroupDisagrees, Unit::Metres, 0.010),
    (Own::DisagreesTimes, Unit::Times, 3.0),
    (Own::LeastLink, Unit::Metres, 0.001),
    (Own::TargetAccuracy, Unit::Metres, 0.003),
    (Own::WeakOverlap, Unit::Percent, 20.0),
    (Own::OverlapsWell, Unit::Percent, 30.0),
    (Own::WideStart, Unit::Metres, 2.0),
    (Own::WideStep, Unit::Metres, 0.4),
    (Own::OverlapSample, Unit::Count, 2000.0),
    (Own::Rounds, Unit::Count, 3.0),
];

/// What the fit of a pair starts with here and not in the Align window.
pub(super) const NEAR: &[(FitSetting, f64)] = &[
    (FitSetting::SearchStart, 0.5),
    (FitSetting::SearchStep, 0.1),
    (FitSetting::LeastOverlap, 10.0),
    (FitSetting::Reach, 5.0),
];

/// A setting of the window: of the adjustment, or of the fit of a pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Own(Own),
    Fit(FitSetting),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    own: Vec<f64>,
    pub fit: FitSettings,
}

impl Default for Settings {
    fn default() -> Self {
        let mut fit = FitSettings::default();
        for (setting, value) in NEAR {
            fit.set(*setting, *value);
        }
        Self { own: OWN.iter().map(|(_, _, start)| *start).collect(), fit }
    }
}

impl Settings {
    pub fn own(&self, setting: Own) -> f64 {
        self.own[setting as usize]
    }

    pub fn get(&self, setting: Setting) -> f64 {
        match setting {
            Setting::Own(own) => self.own(own),
            Setting::Fit(fit) => self.fit.get(fit),
        }
    }

    /// Takes a typed value; `false`, and nothing changes, when it is not one
    /// the setting can have.
    pub fn set(&mut self, setting: Setting, value: f64) -> bool {
        match setting {
            Setting::Own(own) => {
                let good = OWN[own as usize].1.takes(value);
                if good {
                    self.own[own as usize] = value;
                }
                good
            }
            Setting::Fit(fit) => self.fit.set(fit, value),
        }
    }

    /// Whether the settings go together: the search distances go down from the
    /// first to the last, and no search takes more steps than [`MOST_STEPS`].
    pub fn in_order(&self) -> bool {
        self.fit.in_order()
            && self.own(Own::WideStart) >= self.fit.get(FitSetting::SearchEnd)
            && self.own(Own::WideStart) / self.own(Own::WideStep) <= MOST_STEPS
    }

    pub fn options(&self, level_held: bool, look_elsewhere: bool) -> AdjustOptions {
        let mut fit = self.fit.fit(&Choices { scale: 1.0, level_held, nothing_moved: false });
        match &mut fit.other_positions {
            // nothing was picked: there is no such place to compare with
            Some(others) if look_elsewhere => others.pick_accuracy = None,
            others => *others = None,
        }
        AdjustOptions {
            fit,
            wide_start: self.own(Own::WideStart),
            wide_step: self.own(Own::WideStep),
            overlaps_well: self.own(Own::OverlapsWell) / 100.0,
            sample: self.own(Own::OverlapSample) as usize,
            link_accuracy: self.own(Own::LeastLink),
            clear_factor: self.own(Own::DisagreesTimes),
            disagrees: self.own(Own::Disagrees),
            inside_disagrees: self.own(Own::GroupDisagrees),
            rounds: self.own(Own::Rounds) as usize,
        }
    }
}
