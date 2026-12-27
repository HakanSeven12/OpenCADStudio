//! The numbers the fit uses: shown in the window with their units, so that
//! nothing is decided out of sight. The values they start with are those the
//! made-up scans of the crate's tests are fitted with.

use ocs_cloud_align::cloud::IndexOptions;
use ocs_cloud_align::fine_fit::{FineFitOptions, FitLevel, MethodChoice, RobustKind, RobustOptions};
use ocs_cloud_align::points_fit::ScaleMode;
use ocs_cloud_align::positions::OtherPositionsOptions;
use ocs_cloud_align::see_through::SeeThroughOptions;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Metres,
    Degrees,
    Percent,
    /// Millimetres for every metre from the scanner.
    MmPerM,
    /// A plain number.
    Times,
    /// A whole number of one or more.
    Count,
}

impl Unit {
    pub fn symbol(self) -> &'static str {
        match self {
            Unit::Metres => "m",
            Unit::Degrees => "°",
            Unit::Percent => "%",
            Unit::MmPerM => "mm/m",
            Unit::Times | Unit::Count => "",
        }
    }

    /// Whether a setting of this unit can have the value.
    pub fn takes(self, value: f64) -> bool {
        value.is_finite()
            && value > 0.0
            && match self {
                Unit::Percent => value <= 100.0,
                Unit::Degrees => value <= 180.0,
                Unit::Count => value.fract() == 0.0 && value <= 1e9,
                _ => true,
            }
    }
}

macro_rules! settings {
    ($($name:ident, $unit:ident, $start:expr;)*) => {
        /// The settings, in the order the window shows them.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Setting { $($name,)* }

        /// Every setting with its unit and the value it starts with.
        pub const SETTINGS: &[(Setting, Unit, f64)] = &[$((Setting::$name, Unit::$unit, $start),)*];
    };
}

settings! {
    // the picks
    PickAccuracy, Metres, 0.3;
    // the points
    Spacing, Metres, 0.05;
    NormalRadius, Metres, 0.8;
    NormalPoints, Count, 4.0;
    LeafSize, Count, 16.0;
    // the search for partners
    SearchStart, Metres, 2.0;
    SearchStep, Metres, 0.4;
    SearchEnd, Metres, 0.1;
    ThinShare, Percent, 25.0;
    Rounds, Count, 30.0;
    NormalAngle, Degrees, 2.9;
    WeightFactor, Times, 2.5;
    SmallestSpread, Metres, 0.01;
    // what is accepted
    LeastOverlap, Percent, 20.0;
    MostMiss, Metres, 0.05;
    MostUnsettled, Metres, 0.001;
    MostMove, Metres, 5.0;
    MostTurn, Degrees, 11.5;
    MostLean, Degrees, 0.057;
    ScaleSlope, MmPerM, 0.2;
    ClearFactor, Times, 3.0;
    LeastHold, Times, 30.0;
    LooseSlide, Metres, 0.05;
    LooseTurn, Degrees, 0.057;
    RestMove, Metres, 0.000001;
    RestTurn, Degrees, 0.000006;
    // the air a scanner looked through
    AirAngle, Degrees, 1.0;
    AirMargin, Metres, 0.05;
    AirSpacing, Metres, 0.1;
    AirShare, Percent, 5.0;
    // the other places
    Reach, Metres, 12.0;
    ReachStep, Metres, 0.25;
    ReachSample, Count, 1500.0;
    ReachTries, Count, 12.0;
    RivalShare, Percent, 50.0;
    SamePlace, Metres, 0.5;
    SameTurn, Degrees, 2.9;
    ClearShare, Percent, 0.5;
    ClearTimes, Times, 3.0;
    ThingGap, Metres, 0.3;
}

/// The value of every setting.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings(Vec<f64>);

impl Default for Settings {
    fn default() -> Self {
        Self(SETTINGS.iter().map(|(_, _, start)| *start).collect())
    }
}

/// What a surveyor decides beside the numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Choices {
    /// The plan scale, held.
    pub scale: f64,
    pub level_held: bool,
    /// Nothing moved, came or left between the scans: then the biggest
    /// things in the air count too.
    pub nothing_moved: bool,
}

/// With things that can have moved, so many of the biggest do not count: one
/// car that moved is there twice, once for each scan.
const LEAVE_OUT: usize = 2;

/// The most steps of one search. The search for other places keeps a number
/// for every step east and north, so its memory grows with the square.
pub(crate) const MOST_STEPS: f64 = 2000.0;

impl Settings {
    pub fn get(&self, setting: Setting) -> f64 {
        self.0[setting as usize]
    }

    /// Takes a typed value; `false`, and nothing changes, when it is not one
    /// the setting can have.
    pub fn set(&mut self, setting: Setting, value: f64) -> bool {
        let good = SETTINGS[setting as usize].1.takes(value);
        if good {
            self.0[setting as usize] = value;
        }
        good
    }

    fn count(&self, setting: Setting) -> usize {
        self.get(setting) as usize
    }

    fn share(&self, setting: Setting) -> f64 {
        self.get(setting) / 100.0
    }

    fn angle(&self, setting: Setting) -> f64 {
        self.get(setting).to_radians()
    }

    /// Whether the settings go together: the search distances go down from the
    /// first to the last, and no search takes more steps than [`MOST_STEPS`].
    pub fn in_order(&self) -> bool {
        let steps = |whole: Setting, step: Setting| self.get(whole) / self.get(step);
        self.get(Setting::SearchStart) >= self.get(Setting::SearchEnd)
            && steps(Setting::SearchStart, Setting::SearchStep) <= MOST_STEPS
            && steps(Setting::Reach, Setting::ReachStep) <= MOST_STEPS
    }

    pub fn index(&self) -> IndexOptions {
        IndexOptions {
            leaf_size: self.count(Setting::LeafSize),
            normal_radius: Some(self.get(Setting::NormalRadius)),
            min_neighbours: self.count(Setting::NormalPoints),
        }
    }

    pub fn fit(&self, choices: &Choices) -> FineFitOptions {
        FineFitOptions {
            search_start: self.get(Setting::SearchStart),
            search_step: self.get(Setting::SearchStep),
            search_end: self.get(Setting::SearchEnd),
            max_iterations: self.count(Setting::Rounds),
            level: if choices.level_held { FitLevel::Held } else { FitLevel::Free },
            scale: ScaleMode::Held(choices.scale),
            robust: RobustOptions {
                kind: RobustKind::Tukey,
                factor: self.get(Setting::WeightFactor),
                min_spread: self.get(Setting::SmallestSpread),
            },
            min_overlap_share: self.share(Setting::LeastOverlap),
            max_miss: self.get(Setting::MostMiss),
            thin_ratio: self.share(Setting::ThinShare),
            method: MethodChoice::Auto,
            max_flatness: None,
            weak_slide_accuracy: self.get(Setting::LooseSlide),
            weak_turn_accuracy: self.angle(Setting::LooseTurn),
            min_move: self.get(Setting::RestMove),
            min_turn: self.angle(Setting::RestTurn),
            max_move: self.get(Setting::MostMove),
            max_turn: self.angle(Setting::MostTurn),
            grow_slope: self.get(Setting::ScaleSlope) / 1000.0,
            max_lean: self.angle(Setting::MostLean),
            clear_factor: self.get(Setting::ClearFactor),
            max_normal_angle: self.angle(Setting::NormalAngle),
            min_hold: self.get(Setting::LeastHold),
            max_unsettled_move: self.get(Setting::MostUnsettled),
            see_through: Some(SeeThroughOptions {
                angle: self.angle(Setting::AirAngle),
                margin: self.get(Setting::AirMargin),
                spacing: self.get(Setting::AirSpacing),
                max_share: self.share(Setting::AirShare),
            }),
            other_positions: Some(OtherPositionsOptions {
                reach: self.get(Setting::Reach),
                step: self.get(Setting::ReachStep),
                sample: self.count(Setting::ReachSample),
                same_place: self.get(Setting::SamePlace),
                same_turn: self.angle(Setting::SameTurn),
                max_tries: self.count(Setting::ReachTries),
                clear_share: self.share(Setting::ClearShare),
                clear_times: self.get(Setting::ClearTimes),
                leave_out: if choices.nothing_moved { 0 } else { LEAVE_OUT },
                thing_gap: self.get(Setting::ThingGap),
                rival_share: self.share(Setting::RivalShare),
                pick_accuracy: Some(self.get(Setting::PickAccuracy)),
            }),
        }
    }
}
