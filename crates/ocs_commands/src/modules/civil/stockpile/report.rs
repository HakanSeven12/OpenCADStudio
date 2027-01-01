//! The report of the piles: the numbers and the settings, as text and
//! as csv.
//!
//! The areas and the volumes are given in square metres and cubic metres,
//! so the report can be read next to the numbers of a weighbridge. The
//! settings are given as they were typed, in the units of the drawing.

use super::params::MetresPerUnit;
use super::volume::PileResult;
use std::time::Duration;

/// What was measured of the yard.
#[derive(Clone, Debug)]
pub struct Report {
    /// The piles that were measured.
    pub piles: Vec<PileResult>,
    /// The settings that were used, one line each.
    pub settings: Vec<(String, String)>,
    /// How many metres one unit of the drawing is.
    pub unit: MetresPerUnit,
    /// How long the work took.
    pub elapsed: Duration,
}

impl Report {
    /// A report of the given piles.
    pub fn new(
        piles: Vec<PileResult>,
        settings: Vec<(String, String)>,
        unit: MetresPerUnit,
        elapsed: Duration,
    ) -> Self {
        Self {
            piles,
            settings,
            unit,
            elapsed,
        }
    }

    /// The number of the report, as a line of the text.
    pub fn to_text(&self) -> String {
        let square = self.unit.get().powi(2);
        let cube = self.unit.get().powi(3);
        let mut out = String::from("stockpile report\n");
        out.push_str(&format!("  piles          {}\n", self.piles.len()));
        out.push_str(&format!("  time           {:.3} s\n", self.elapsed.as_secs_f64()));
        out.push_str(&format!("  one unit is    {:.3} m\n", self.unit.get()));
        out.push_str("  settings\n");
        for (name, value) in &self.settings {
            out.push_str(&format!("    {:<22}{}\n", name, value));
        }
        out.push_str("  piles\n");
        for pile in &self.piles {
            out.push_str(&format!("    {}\n", pile.name));
            out.push_str(&format!(
                "      toe area           {:.2} m2\n",
                pile.toe_area * square
            ));
            out.push_str(&format!("      base               {}\n", describe_base(pile)));
            out.push_str(&format!(
                "      volume above       {:.2} m3\n",
                pile.volume_above * cube
            ));
            out.push_str(&format!(
                "      volume below       {:.2} m3\n",
                pile.volume_below * cube
            ));
            match pile.tonnes {
                Some(tonnes) => out.push_str(&format!("      tonnes             {:.2} t\n", tonnes)),
                None => out.push_str("      tonnes             no density given\n"),
            }
            match pile.highest {
                Some(highest) => out.push_str(&format!(
                    "      highest point      {:.2} m above the base at {:.2}, {:.2}\n",
                    highest.above_base, highest.e, highest.n
                )),
                None => out.push_str("      highest point      no point inside the toe\n"),
            }
            out.push_str(&format!("      measured           {}\n", pile.method.name()));
        }
        out
    }

    /// The report as comma separated values: the piles first, then the
    /// settings.
    pub fn to_csv(&self) -> String {
        let square = self.unit.get().powi(2);
        let cube = self.unit.get().powi(3);
        let mut out = String::from(
            "name,toe_area_m2,base_kind,base_level_m,slope_east,slope_north,volume_above_m3,volume_below_m3,tonnes,highest_above_base_m,highest_east,highest_north,method\n",
        );
        for pile in &self.piles {
            out.push_str(&format!(
                "{},{:.3},{},{},{},{},{:.3},{:.3},{},{},{},{},{}\n",
                pile.name,
                pile.toe_area * square,
                pile.base.kind.name(),
                number(pile.base.level),
                number(pile.base.slope_east),
                number(pile.base.slope_north),
                pile.volume_above * cube,
                pile.volume_below * cube,
                match pile.tonnes {
                    Some(tonnes) => format!("{tonnes:.3}"),
                    None => String::new(),
                },
                match pile.highest {
                    Some(highest) => fixed(highest.above_base),
                    None => String::new(),
                },
                match pile.highest {
                    Some(highest) => fixed(highest.e),
                    None => String::new(),
                },
                match pile.highest {
                    Some(highest) => fixed(highest.n),
                    None => String::new(),
                },
                pile.method.name(),
            ));
        }
        out.push_str("\nsetting,value\n");
        for (name, value) in &self.settings {
            out.push_str(&format!("{name},{value}\n"));
        }
        out
    }
}

/// The base of a pile, as one line of the report.
fn describe_base(pile: &PileResult) -> String {
    let mut out = pile.base.kind.name().to_string();
    if let Some(level) = pile.base.level {
        out.push_str(&format!(" at {level:.3} m"));
    }
    if let (Some(east), Some(north)) = (pile.base.slope_east, pile.base.slope_north) {
        out.push_str(&format!(", falling {east:.5} to the east and {north:.5} to the north"));
    }
    out
}

/// A length of the csv. The places are cut here: in the row they would cut the
/// text.
fn fixed(value: f64) -> String {
    format!("{value:.3}")
}

/// A number of the report, empty when there is none.
fn number(value: Option<f64>) -> String {
    match value {
        Some(value) => format!("{value:.5}"),
        None => String::new(),
    }
}
