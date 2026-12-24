//! The settings of STOCKPILEVOLUME, typed as `NAME=value`.
//!
//! None has a default: a setting the run needs and nobody typed is named,
//! and the run does not start. Which ones are needed depends on the choices
//! typed: a found toe needs the pile search's sizes, a drawn toe does not.

use std::collections::BTreeMap;

/// What a setting takes.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A length above zero, in drawing units.
    Length,
    /// An area above zero, in square drawing units.
    Area,
    /// A level: any number, in drawing units.
    Level,
    /// A bulk density above zero in tonnes per cubic metre, or OFF.
    DensityOrOff,
    /// One of the given words.
    Choice(&'static [&'static str]),
    /// A name (of a surface of the drawing).
    Name,
}

/// One setting: its name, what it takes and what it does.
#[derive(Copy, Clone, Debug)]
pub struct Setting {
    /// The name typed before the `=`.
    pub name: &'static str,
    /// What it takes.
    pub kind: Kind,
    /// What it does, in English (the source text of the locale catalog).
    pub meaning: &'static str,
}

/// Every setting of STOCKPILEVOLUME.
pub const SETTINGS: [Setting; 15] = [
    Setting { name: "POINTS", kind: Kind::Choice(&["GROUND", "ALL"]), meaning: "Which points: GROUND (classes of a LAS file or from POINTCLOUDCLASSIFY) or ALL." },
    Setting { name: "TOE", kind: Kind::Choice(&["FIND", "DRAWN"]), meaning: "FIND the piles, or DRAWN: the closed outlines selected with the cloud." },
    Setting { name: "BASE", kind: Kind::Choice(&["LEVEL", "PLANE", "SURFACE"]), meaning: "The base: a flat LEVEL, a PLANE fitted through the ground at a drawn toe, or a SURFACE of the drawing." },
    Setting { name: "LEVEL", kind: Kind::Level, meaning: "The level of a flat base." },
    Setting { name: "BASESURFACE", kind: Kind::Name, meaning: "The name of the surface the piles stand on (an earlier survey of the bare yard)." },
    Setting { name: "PILEHEIGHT", kind: Kind::Length, meaning: "How high above the base the ground has to stand to be a pile." },
    Setting { name: "PILEAREA", kind: Kind::Area, meaning: "The smallest plan area a pile may have." },
    Setting { name: "TOETOLERANCE", kind: Kind::Length, meaning: "How far above the base the ground has to rise for the toe to be there." },
    Setting { name: "LINKRADIUS", kind: Kind::Length, meaning: "Points of a pile closer than this belong to the same pile." },
    Setting { name: "INDEXCELL", kind: Kind::Length, meaning: "The cell of the grid the points are found in (about the point spacing)." },
    Setting { name: "CONTEXTRADIUS", kind: Kind::Length, meaning: "How far around the toe the ground is taken into the pile's surface." },
    Setting { name: "METHOD", kind: Kind::Choice(&["OVERLAY", "GRID", "AUTO"]), meaning: "The volume: OVERLAY of the two surfaces, on a GRID, or AUTO (overlay, else grid)." },
    Setting { name: "GRIDSTEP", kind: Kind::Length, meaning: "The step of the grid for METHOD=GRID or AUTO." },
    Setting { name: "DENSITY", kind: Kind::DensityOrOff, meaning: "The bulk density in tonnes per cubic metre for the tonnes, or OFF." },
    Setting { name: "REPORT", kind: Kind::Name, meaning: "The text report's file (a CSV goes next to it), or OFF." },
];

/// A value typed.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// A number.
    Number(f64),
    /// OFF.
    Off,
    /// A word or a name, as typed (choices in capitals).
    Word(String),
}

/// Why a word was refused.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// No setting has this name.
    Unknown(String),
    /// The name has no value after the `=`.
    NoValue(&'static str),
    /// The value is not what the setting takes.
    Wrong {
        /// The setting.
        name: &'static str,
        /// What it takes.
        kind: Kind,
        /// What was typed.
        text: String,
    },
}

/// The settings typed so far.
#[derive(Clone, Debug, Default)]
pub struct Typed {
    values: BTreeMap<&'static str, Value>,
}

/// The setting called `name`, in any case.
pub fn setting(name: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|s| s.name.eq_ignore_ascii_case(name))
}

fn read_value(s: &'static Setting, text: &str, length: &dyn Fn(&str) -> Option<f64>, number: &dyn Fn(&str) -> Option<f64>) -> Result<Value, Refused> {
    let wrong = || Refused::Wrong { name: s.name, kind: s.kind, text: text.to_string() };
    let off = text.eq_ignore_ascii_case("OFF");
    match s.kind {
        Kind::Length => length(text).filter(|v| v.is_finite() && *v > 0.0).map(Value::Number).ok_or_else(wrong),
        Kind::Area => number(text).filter(|v| v.is_finite() && *v > 0.0).map(Value::Number).ok_or_else(wrong),
        Kind::Level => length(text).filter(|v| v.is_finite()).map(Value::Number).ok_or_else(wrong),
        Kind::DensityOrOff if off => Ok(Value::Off),
        Kind::DensityOrOff => number(text).filter(|v| v.is_finite() && *v > 0.0).map(Value::Number).ok_or_else(wrong),
        Kind::Choice(words) => words.iter().find(|w| w.eq_ignore_ascii_case(text)).map(|w| Value::Word(w.to_string())).ok_or_else(wrong),
        Kind::Name if off => Ok(Value::Off),
        Kind::Name => Ok(Value::Word(text.trim_matches('"').to_string())),
    }
}

/// The base of the run.
#[derive(Clone, Debug, PartialEq)]
pub enum BaseChoice {
    /// A flat level.
    Level(f64),
    /// A plane fitted through the ground at each drawn toe.
    Plane,
    /// The surface of the drawing with this name.
    Surface(String),
}

/// What the run needs, read from the settings typed.
#[derive(Clone, Debug, PartialEq)]
pub struct Choices {
    /// Only the ground points of the cloud.
    pub ground_only: bool,
    /// The toes are found (else drawn).
    pub find: bool,
    /// The base.
    pub base: BaseChoice,
    /// The pile search, for found toes: height, area, tolerance, link radius.
    pub search: Option<[f64; 4]>,
    /// The index cell.
    pub cell: f64,
    /// The context radius.
    pub context: f64,
    /// The method: "OVERLAY", "GRID" or "AUTO".
    pub method: String,
    /// The grid step, for GRID and AUTO.
    pub grid: Option<f64>,
    /// The bulk density, when typed.
    pub density: Option<f64>,
}

/// Why the settings typed do not make a run.
#[derive(Clone, Debug, PartialEq)]
pub enum NotReady {
    /// These settings are needed and nobody typed them.
    Missing(Vec<&'static str>),
    /// A plane base fitted through the toe needs a drawn toe.
    PlaneNeedsDrawnToe,
}

impl Typed {
    /// Take the words `NAME=value`; all or nothing.
    pub fn take(&mut self, words: &[&str], length: impl Fn(&str) -> Option<f64>, number: impl Fn(&str) -> Option<f64>) -> Result<usize, Refused> {
        let mut read = Vec::new();
        for word in words {
            let (name, text) = word.split_once('=').unwrap_or((word, ""));
            let Some(s) = setting(name) else { return Err(Refused::Unknown(word.to_string())) };
            if text.is_empty() {
                return Err(Refused::NoValue(s.name));
            }
            read.push((s.name, read_value(s, text, &length, &number)?));
        }
        let count = read.len();
        self.values.extend(read);
        Ok(count)
    }

    /// The value typed for `name`.
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.values.get(setting(name)?.name)
    }

    fn number(&self, name: &str) -> Option<f64> {
        match self.get(name) {
            Some(Value::Number(v)) => Some(*v),
            _ => None,
        }
    }

    fn word(&self, name: &str) -> Option<&str> {
        match self.get(name) {
            Some(Value::Word(w)) => Some(w),
            _ => None,
        }
    }

    /// The file the report goes to, when one is typed.
    pub fn report(&self) -> Option<&str> {
        self.word("REPORT").filter(|w| !w.is_empty())
    }

    /// The settings the run needs, or what is missing.
    pub fn choices(&self) -> Result<Choices, NotReady> {
        let mut missing: Vec<&'static str> = Vec::new();
        let mut need = |name: &'static str, here: bool| {
            if !here {
                missing.push(name);
            }
        };
        need("POINTS", self.word("POINTS").is_some());
        need("TOE", self.word("TOE").is_some());
        need("BASE", self.word("BASE").is_some());
        let find = self.word("TOE") == Some("FIND");
        match self.word("BASE") {
            Some("LEVEL") => need("LEVEL", self.number("LEVEL").is_some()),
            Some("SURFACE") => need("BASESURFACE", self.word("BASESURFACE").is_some()),
            _ => {}
        }
        if find {
            for name in ["PILEHEIGHT", "PILEAREA", "TOETOLERANCE", "LINKRADIUS"] {
                need(name, self.number(name).is_some());
            }
        }
        need("INDEXCELL", self.number("INDEXCELL").is_some());
        need("CONTEXTRADIUS", self.number("CONTEXTRADIUS").is_some());
        need("METHOD", self.word("METHOD").is_some());
        if matches!(self.word("METHOD"), Some("GRID" | "AUTO")) {
            need("GRIDSTEP", self.number("GRIDSTEP").is_some());
        }
        if !missing.is_empty() {
            return Err(NotReady::Missing(missing));
        }
        if find && self.word("BASE") == Some("PLANE") {
            return Err(NotReady::PlaneNeedsDrawnToe);
        }
        let n = |name| self.number(name).unwrap_or_default();
        let base = match self.word("BASE") {
            Some("LEVEL") => BaseChoice::Level(n("LEVEL")),
            Some("PLANE") => BaseChoice::Plane,
            _ => BaseChoice::Surface(self.word("BASESURFACE").unwrap_or_default().to_string()),
        };
        Ok(Choices {
            ground_only: self.word("POINTS") == Some("GROUND"),
            find,
            base,
            search: find.then(|| [n("PILEHEIGHT"), n("PILEAREA"), n("TOETOLERANCE"), n("LINKRADIUS")]),
            cell: n("INDEXCELL"),
            context: n("CONTEXTRADIUS"),
            method: self.word("METHOD").unwrap_or_default().to_string(),
            grid: self.number("GRIDSTEP"),
            density: self.number("DENSITY"),
        })
    }

    /// The settings as typed, for the report.
    pub fn described(&self) -> Vec<(String, String)> {
        self.values
            .iter()
            .filter(|(name, _)| **name != "REPORT")
            .map(|(name, value)| {
                let text = match value {
                    Value::Number(v) => v.to_string(),
                    Value::Off => "OFF".to_string(),
                    Value::Word(w) => w.clone(),
                };
                (name.to_string(), text)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(t: &str) -> Option<f64> {
        t.parse().ok()
    }

    #[test]
    fn nothing_typed_names_what_is_needed() {
        let typed = Typed::default();
        let Err(NotReady::Missing(missing)) = typed.choices() else { panic!() };
        assert_eq!(missing, ["POINTS", "TOE", "BASE", "INDEXCELL", "CONTEXTRADIUS", "METHOD"]);
    }

    #[test]
    fn a_found_toe_needs_the_search_and_a_grid_needs_its_step() {
        let mut typed = Typed::default();
        typed.take(&["points=ground", "TOE=find", "BASE=LEVEL", "INDEXCELL=1", "CONTEXTRADIUS=4", "METHOD=auto"], plain, plain).unwrap();
        let Err(NotReady::Missing(missing)) = typed.choices() else { panic!() };
        assert_eq!(missing, ["LEVEL", "PILEHEIGHT", "PILEAREA", "TOETOLERANCE", "LINKRADIUS", "GRIDSTEP"]);
        typed.take(&["LEVEL=-2.5", "PILEHEIGHT=0.5", "PILEAREA=10", "TOETOLERANCE=0.05", "LINKRADIUS=2", "GRIDSTEP=0.5"], plain, plain).unwrap();
        let choices = typed.choices().unwrap();
        assert!(choices.ground_only && choices.find);
        assert_eq!(choices.base, BaseChoice::Level(-2.5));
        assert_eq!(choices.search, Some([0.5, 10.0, 0.05, 2.0]));
        assert_eq!(choices.density, None);
    }

    #[test]
    fn a_plane_base_needs_a_drawn_toe() {
        let mut typed = Typed::default();
        typed.take(&["POINTS=ALL", "TOE=FIND", "BASE=PLANE", "INDEXCELL=1", "CONTEXTRADIUS=4", "METHOD=OVERLAY", "PILEHEIGHT=0.5", "PILEAREA=10", "TOETOLERANCE=0.05", "LINKRADIUS=2"], plain, plain).unwrap();
        assert_eq!(typed.choices(), Err(NotReady::PlaneNeedsDrawnToe));
        typed.take(&["TOE=DRAWN"], plain, plain).unwrap();
        assert_eq!(typed.choices().unwrap().base, BaseChoice::Plane);
    }

    #[test]
    fn a_wrong_word_keeps_nothing_of_the_line() {
        let mut typed = Typed::default();
        let refused = typed.take(&["INDEXCELL=1", "PILEHEIGHT=-1"], plain, plain).unwrap_err();
        assert!(matches!(refused, Refused::Wrong { name: "PILEHEIGHT", .. }));
        assert!(typed.get("INDEXCELL").is_none());
        assert_eq!(typed.take(&["COLOUR=RED"], plain, plain), Err(Refused::Unknown("COLOUR=RED".into())));
        assert_eq!(typed.take(&["METHOD"], plain, plain), Err(Refused::NoValue("METHOD")));
        assert!(typed.take(&["METHOD=SOMETIMES"], plain, plain).is_err());
        typed.take(&["DENSITY=OFF", "REPORT=OFF"], plain, plain).unwrap();
        assert_eq!(typed.report(), None);
    }
}
