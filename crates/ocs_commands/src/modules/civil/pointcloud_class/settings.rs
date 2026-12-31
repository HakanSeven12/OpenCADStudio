//! The settings of POINTCLOUDCLASSIFY as they are typed on the command line,
//! `NAME=value`, and the settings of a run made from them.
//!
//! No setting has a default: every one is a size, a count or a limit that
//! differs from one job to the next. A run starts only when every setting it
//! needs is typed; the missing ones are named.

use super::buildings::BuildingSettings;
use super::csf::{ClothSettings, PlaneFitSettings, SlopeFitSettings};
use super::height_above_ground::{HeightBand, HeightBands};
use super::noise::NoiseSettings;
use super::params::*;
use super::pipeline::PipelineSettings;
use super::points::Class;
use std::collections::BTreeMap;

/// What a setting holds.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A length above zero, in drawing units.
    Length,
    /// A length of zero or more, in drawing units.
    LengthOrZero,
    /// A whole number of one or more.
    Count,
    /// A whole number of zero or more.
    CountOrZero,
    /// A number from 0 to 1.
    Share,
    /// A rise over a run, above zero.
    Slope,
    /// A length of zero or more, or OFF.
    LengthOrOff,
    /// A length above zero, or OFF.
    PositiveOrOff,
}

/// One setting: its name on the command line, what it holds, and what it
/// means (for the list of settings).
#[derive(Copy, Clone, Debug)]
pub struct Setting {
    /// The name typed before `=`.
    pub name: &'static str,
    /// What it holds.
    pub kind: Kind,
    /// One line on what it does.
    pub meaning: &'static str,
}

const fn s(name: &'static str, kind: Kind, meaning: &'static str) -> Setting {
    Setting { name, kind, meaning }
}

/// Every setting, in the order of the work.
pub const SETTINGS: [Setting; 33] = [
    s("NEIGHBOURS", Kind::Count, "Neighbours a point is compared with in the noise search"),
    s("SIGMA", Kind::Slope, "Standard deviations a point may sit from the others before it is an outlier"),
    s("NOISERADIUS", Kind::Length, "Radius of the noise search"),
    s("MINNEIGHBOURS", Kind::CountOrZero, "Fewest neighbours within the noise radius before a point is alone"),
    s("NOISEROUNDS", Kind::Count, "Rounds of the outlier search"),
    s("LOWNOISE", Kind::LengthOrZero, "Depth below the ground for low noise"),
    s("HIGHNOISE", Kind::LengthOrZero, "Height above the ground for high noise"),
    s("DROP", Kind::LengthOrZero, "Depth below its neighbours for a point that hangs below the cloud"),
    s("CLOTHSIZE", Kind::Length, "Distance between the nodes of the cloth"),
    s("RIGIDNESS", Kind::Share, "Stiffness of the cloth, 0 loose to 1 stiff"),
    s("ITERATIONS", Kind::Count, "Steps of the falling cloth"),
    s("STEP", Kind::Length, "How far the cloth falls in one step"),
    s("THRESHOLD", Kind::Length, "Greatest distance from the cloth for a ground point"),
    s("SEARCHRADIUS", Kind::Length, "Radius in which points hold up a node of the cloth"),
    s("MARGIN", Kind::LengthOrZero, "Clearance of the cloth above the cloud at the start"),
    s("MAXSLOPE", Kind::Slope, "Steepest ground, as a rise over a run"),
    s("SUPPORTRADIUS", Kind::Length, "Radius in which the ground holds up a point"),
    s("SLOPEFIT", Kind::LengthOrOff, "Height difference of the slope post-processing, or OFF"),
    s("SLOPEPASSES", Kind::Count, "Passes of the slope post-processing (not needed when SLOPEFIT is OFF)"),
    s("PLANEFIT", Kind::PositiveOrOff, "Radius of the plane fit on steep breaks, or OFF"),
    s("PLANEPOINTS", Kind::Count, "Fewest ground points for a plane (not needed when PLANEFIT is OFF)"),
    s("PLANEPASSES", Kind::Count, "Passes of the plane fit (not needed when PLANEFIT is OFF)"),
    s("INDEXCELL", Kind::Length, "Cell size of the neighbour search"),
    s("SURFACECELL", Kind::Length, "Cell size of the ground surface the heights are measured from"),
    s("LOWVEG", Kind::LengthOrZero, "Height above ground where low vegetation starts"),
    s("MEDIUMVEG", Kind::LengthOrZero, "Height above ground where medium vegetation starts"),
    s("HIGHVEG", Kind::LengthOrZero, "Height above ground where high vegetation starts"),
    s("VEGTOP", Kind::LengthOrZero, "Height above ground where high vegetation ends"),
    s("BUILDINGHEIGHT", Kind::LengthOrZero, "Height above ground where the building search starts"),
    s("BUILDINGRADIUS", Kind::Length, "Radius of the plane fit of the building search"),
    s("FLATNESS", Kind::Length, "Greatest distance of a roof point from its plane"),
    s("BUILDINGSIZE", Kind::Length, "Smallest size of a roof plane"),
    s("BUILDINGPOINTS", Kind::Count, "Fewest points of a roof plane"),
];

/// A value as it was read.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Value {
    /// A number.
    Number(f64),
    /// OFF.
    Off,
}

/// The settings typed so far, by name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Typed {
    values: BTreeMap<&'static str, Value>,
}

/// Why a typed setting was refused. The command line turns it into a
/// sentence in the user's language.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// A word that is no setting.
    Unknown(String),
    /// A setting without `=value`.
    NoValue(&'static str),
    /// A value that does not fit the setting.
    Wrong { name: &'static str, kind: Kind, text: String },
}

/// The setting with that name, upper or lower case.
pub fn setting(name: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|s| s.name.eq_ignore_ascii_case(name))
}

/// Read `text` as a value of `kind`. `length` reads a length (with unit
/// names and arithmetic), `number` a plain number with arithmetic.
pub fn read_value(
    kind: Kind,
    text: &str,
    length: impl Fn(&str) -> Option<f64>,
    number: impl Fn(&str) -> Option<f64>,
) -> Option<Value> {
    let off = text.trim().eq_ignore_ascii_case("OFF");
    let value = match kind {
        Kind::Length => length(text).filter(|v| v.is_finite() && *v > 0.0)?,
        Kind::LengthOrZero => length(text).filter(|v| v.is_finite() && *v >= 0.0)?,
        Kind::LengthOrOff if off => return Some(Value::Off),
        Kind::LengthOrOff => length(text).filter(|v| v.is_finite() && *v >= 0.0)?,
        Kind::PositiveOrOff if off => return Some(Value::Off),
        Kind::PositiveOrOff => length(text).filter(|v| v.is_finite() && *v > 0.0)?,
        Kind::Count => number(text).filter(|v| v.fract() == 0.0 && *v >= 1.0 && *v <= 1e9)?,
        Kind::CountOrZero => number(text).filter(|v| v.fract() == 0.0 && *v >= 0.0 && *v <= 1e9)?,
        Kind::Share => number(text).filter(|v| (0.0..=1.0).contains(v))?,
        Kind::Slope => number(text).filter(|v| v.is_finite() && *v > 0.0)?,
    };
    Some(Value::Number(value))
}

impl Typed {
    /// Take the `NAME=value` words of `text`. Nothing is taken when one of
    /// them is refused.
    pub fn take(
        &mut self,
        words: &[&str],
        length: impl Fn(&str) -> Option<f64>,
        number: impl Fn(&str) -> Option<f64>,
    ) -> Result<usize, Refused> {
        let mut read = Vec::new();
        for word in words {
            let (name, text) = word.split_once('=').unwrap_or((word, ""));
            let Some(setting) = setting(name.trim()) else {
                return Err(Refused::Unknown(name.trim().to_string()));
            };
            if text.trim().is_empty() {
                return Err(Refused::NoValue(setting.name));
            }
            let Some(value) = read_value(setting.kind, text, &length, &number) else {
                return Err(Refused::Wrong { name: setting.name, kind: setting.kind, text: text.trim().to_string() });
            };
            read.push((setting.name, value));
        }
        let count = read.len();
        self.values.extend(read);
        Ok(count)
    }

    /// The value typed for a setting.
    pub fn get(&self, name: &str) -> Option<Value> {
        self.values.get(name).copied()
    }

    /// The settings a run needs that are not typed yet, in the order of the
    /// work. The passes of a post-processing that is OFF are not needed.
    pub fn missing(&self) -> Vec<&'static str> {
        let off = |name| self.get(name) == Some(Value::Off);
        SETTINGS
            .iter()
            .map(|s| s.name)
            .filter(|name| match *name {
                "SLOPEPASSES" => !off("SLOPEFIT"),
                "PLANEPOINTS" | "PLANEPASSES" => !off("PLANEFIT"),
                _ => true,
            })
            .filter(|name| self.get(name).is_none())
            .collect()
    }

    fn number(&self, name: &str) -> f64 {
        match self.get(name) {
            Some(Value::Number(v)) => v,
            _ => f64::NAN,
        }
    }

    fn count(&self, name: &str) -> usize {
        self.number(name) as usize
    }

    /// The settings of a run, when every needed one is typed and the
    /// vegetation heights rise from LOWVEG to VEGTOP. Err names what is
    /// missing, or says the heights do not rise.
    pub fn pipeline(&self) -> Result<PipelineSettings, Vec<&'static str>> {
        let missing = self.missing();
        if !missing.is_empty() {
            return Err(missing);
        }
        let heights = ["LOWVEG", "MEDIUMVEG", "HIGHVEG", "VEGTOP"].map(|n| self.number(n));
        if heights.windows(2).any(|w| w[0] > w[1]) {
            return Err(vec!["LOWVEG", "MEDIUMVEG", "HIGHVEG", "VEGTOP"]);
        }
        let n = |name| self.number(name);
        let c = |name| self.count(name);
        Ok(PipelineSettings {
            noise: NoiseSettings {
                neighbours: NeighbourCount::new(c("NEIGHBOURS")),
                sigma: SigmaMultiple::new(n("SIGMA")),
                radius: Radius::new(n("NOISERADIUS")),
                min_neighbours: MinNeighbours::new(c("MINNEIGHBOURS")),
                rounds: NoiseRounds::new(c("NOISEROUNDS")),
                low_margin: NoiseLowMargin::new(n("LOWNOISE")),
                high_margin: NoiseHighMargin::new(n("HIGHNOISE")),
                drop: NoiseDrop::new(n("DROP")),
            },
            csf: ClothSettings {
                resolution: ClothResolution::new(n("CLOTHSIZE")),
                rigidness: ClothRigidness::new(n("RIGIDNESS")),
                iterations: ClothIterations::new(c("ITERATIONS")),
                step: ClothStep::new(n("STEP")),
                threshold: ClothThreshold::new(n("THRESHOLD")),
                search_radius: ClothSearchRadius::new(n("SEARCHRADIUS")),
                margin: ClothMargin::new(n("MARGIN")),
                max_slope: MaxGroundSlope::new(n("MAXSLOPE")),
                support_radius: ClothSupportRadius::new(n("SUPPORTRADIUS")),
                object_height: BuildingMinHeight::new(n("BUILDINGHEIGHT")),
                slope_fit: match self.get("SLOPEFIT") {
                    Some(Value::Number(height)) => Some(SlopeFitSettings {
                        height: ClothHeightDifference::new(height),
                        passes: ClothFitPasses::new(c("SLOPEPASSES")),
                    }),
                    _ => None,
                },
                plane_fit: match self.get("PLANEFIT") {
                    Some(Value::Number(radius)) => Some(PlaneFitSettings {
                        radius: Radius::new(radius),
                        min_points: ClothMinPoints::new(c("PLANEPOINTS")),
                        passes: ClothFitPasses::new(c("PLANEPASSES")),
                    }),
                    _ => None,
                },
            },
            index_cell: CellSize::new(n("INDEXCELL")),
            surface_cell: CellSize::new(n("SURFACECELL")),
            bands: HeightBands::new(vec![
                HeightBand::new(heights[0], heights[1], Class::Low),
                HeightBand::new(heights[1], heights[2], Class::Medium),
                HeightBand::new(heights[2], heights[3], Class::High),
            ]),
            buildings: BuildingSettings {
                min_height: BuildingMinHeight::new(n("BUILDINGHEIGHT")),
                neighbourhood: Radius::new(n("BUILDINGRADIUS")),
                flatness: BuildingFlatness::new(n("FLATNESS")),
                min_size: BuildingMinSize::new(n("BUILDINGSIZE")),
                min_points: BuildingMinPoints::new(c("BUILDINGPOINTS")),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> Option<f64> {
        text.trim().parse().ok()
    }

    /// The settings of the test clouds, typed.
    fn typed_example() -> Typed {
        let mut typed = Typed::default();
        let words = "NEIGHBOURS=8 SIGMA=2.5 NOISERADIUS=2 MINNEIGHBOURS=3 NOISEROUNDS=3 LOWNOISE=0.5 \
            HIGHNOISE=3 DROP=1 CLOTHSIZE=0.5 RIGIDNESS=0.5 ITERATIONS=50 STEP=1 THRESHOLD=0.5 \
            SEARCHRADIUS=1.5 MARGIN=1 MAXSLOPE=1 SUPPORTRADIUS=0.7 SLOPEFIT=0.3 SLOPEPASSES=3 \
            PLANEFIT=2 PLANEPOINTS=6 PLANEPASSES=3 INDEXCELL=1 SURFACECELL=1 LOWVEG=0.5 \
            MEDIUMVEG=2 HIGHVEG=5 VEGTOP=1000 BUILDINGHEIGHT=2 BUILDINGRADIUS=2 FLATNESS=0.3 \
            BUILDINGSIZE=6 BUILDINGPOINTS=12";
        let words: Vec<&str> = words.split_whitespace().filter(|w| *w != "\\").collect();
        typed.take(&words, plain, plain).unwrap();
        typed
    }

    #[test]
    fn nothing_typed_names_every_setting() {
        let typed = Typed::default();
        assert_eq!(typed.missing().len(), SETTINGS.len());
        assert!(typed.pipeline().is_err());
    }

    #[test]
    fn every_setting_typed_makes_the_settings_of_the_test_clouds() {
        let typed = typed_example();
        assert!(typed.missing().is_empty());
        let made = typed.pipeline().expect("complete");
        assert_eq!(made.describe(), super::super::test_support::settings().describe());
    }

    #[test]
    fn a_post_processing_that_is_off_needs_no_passes() {
        let mut typed = typed_example();
        typed.values.remove("SLOPEPASSES");
        typed.values.remove("PLANEPOINTS");
        assert_eq!(typed.missing(), vec!["SLOPEPASSES", "PLANEPOINTS"]);
        typed.take(&["slopefit=OFF", "PLANEFIT=off"], plain, plain).unwrap();
        assert!(typed.missing().is_empty());
        let made = typed.pipeline().unwrap();
        assert!(made.csf.slope_fit.is_none() && made.csf.plane_fit.is_none());
    }

    #[test]
    fn a_wrong_word_takes_nothing() {
        let mut typed = Typed::default();
        let refused = typed.take(&["SIGMA=2", "RIGIDNESS=1.5"], plain, plain);
        assert!(matches!(refused, Err(Refused::Wrong { name: "RIGIDNESS", .. })));
        assert_eq!(typed.get("SIGMA"), None);
        assert_eq!(typed.take(&["COLOUR=2"], plain, plain), Err(Refused::Unknown("COLOUR".into())));
        assert_eq!(typed.take(&["STEP"], plain, plain), Err(Refused::NoValue("STEP")));
        assert!(typed.take(&["ITERATIONS=2.5"], plain, plain).is_err());
        assert!(typed.take(&["CLOTHSIZE=0"], plain, plain).is_err());
        assert!(typed.take(&["MARGIN=0"], plain, plain).is_ok());
    }

    #[test]
    fn vegetation_heights_that_do_not_rise_are_refused() {
        let mut typed = typed_example();
        typed.take(&["MEDIUMVEG=6"], plain, plain).unwrap();
        assert!(typed.pipeline().is_err());
    }
}
