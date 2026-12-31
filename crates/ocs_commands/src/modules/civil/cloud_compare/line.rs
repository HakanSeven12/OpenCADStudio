//! The command line of POINTCLOUDCOMPARE. The window builds the same line for
//! what is typed in it, so what a script runs is what the window runs.
//!
//! Every distance on the line is in drawing units, as on that of CUTFILLMAP;
//! `UNIT` only sets how the distances are shown.

use std::collections::BTreeSet;

use document::Handle;

use super::objects::Pick;
use super::settings::{parts, scaled, Field, Typed, WAYS};
use super::NAME;
use crate::modules::civil::conform::{number, words};
use crate::modules::civil::cutfill_map::{yes, Scheme};

/// What a line asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// A handle or a name; none: the only one of the drawing.
    pub cloud: Option<String>,
    pub surface: Option<String>,
    /// IFC references, each by its handle or its name, with the objects chosen.
    pub ifc: Vec<(String, Pick)>,
    pub typed: Typed,
    /// Draw the legend and keep the settings on the cloud.
    pub keep: bool,
    /// The file of the report.
    pub report: Option<String>,
    /// Where the scanner stood, in the drawing.
    pub scanner: Option<[f64; 3]>,
    /// Find the normals and measure nothing.
    pub normals_only: bool,
}

/// The fields with a word of their own that is typed as it is, and whether each
/// is a length in metres.
const WORDS: [(&str, Field, bool); 10] = [
    ("MAXDISTANCE", Field::Most, true),
    ("DECIMALS", Field::Decimals, false),
    ("HEIGHT", Field::TextHeight, false),
    ("FACING", Field::Angle, false),
    ("RADIUS", Field::Radius, true),
    ("SPACING", Field::Spacing, true),
    ("MEANRADIUS", Field::MeanRadius, true),
    ("PLACES", Field::LeastPlaces, false),
    ("THICKNESS", Field::Thickness, false),
    ("BREADTH", Field::Breadth, false),
];

/// No class at all, as the window has it when every one is ticked off.
const NONE: &str = "NONE";

/// More limits than there can be, so that they are said to be too many as in
/// the window.
const MANY: usize = 1000;

/// How much a field's number grows from drawing units to what is typed.
fn grows(field: Field, metres: f64, millimetres: bool) -> f64 {
    if field.in_shown_unit() && millimetres {
        metres * 1000.0
    } else {
        metres
    }
}

/// What a line compares the cloud with.
pub enum With<'a> {
    /// Its name, or its handle.
    Surface(&'a str),
    /// IFC references by their handles, with the objects chosen.
    Objects(&'a [(Handle, Pick)]),
    /// Nothing: the normals alone are found.
    Nothing,
}

/// The line for a cloud, what it is compared with and what is typed. `metres`
/// is the length of a drawing unit.
pub fn write(cloud: Handle, with: &With<'_>, typed: &Typed, metres: f64) -> String {
    let mut line = format!("{NAME} CLOUD {:X}", cloud.value());
    let mut add = |key: &str, value: &str| {
        // a quote ends a value: none can be in it
        let value = value.trim().replace('"', "'");
        if !value.is_empty() {
            line.push_str(&format!(" {key} \"{value}\""));
        }
    };
    let length = |field: Field| {
        let factor = 1.0 / grows(field, metres, typed.millimetres);
        parts(&scaled(typed.get(field), factor)).collect::<Vec<_>>().join(",")
    };
    let measures = !matches!(with, With::Nothing);
    match with {
        With::Surface(surface) => add("SURFACE", surface),
        With::Objects(picks) => {
            for (insert, pick) in picks.iter() {
                add("IFC", &format!("{:X}", insert.value()));
                pick.say().iter().for_each(|(key, value)| add(key, value));
            }
        }
        With::Nothing => add("NORMALSONLY", "YES"),
    }
    if measures {
        add("MEASURE", WAYS.iter().find(|(way, _)| *way == typed.way).map_or("", |(_, key)| key));
    }
    if let Some(only) = &typed.classes {
        let only: Vec<String> = only.iter().map(u8::to_string).collect();
        add("CLASSES", &if only.is_empty() { NONE.to_string() } else { only.join(",") });
    }
    for (class, name) in &typed.names {
        add("CLASSNAME", &format!("{class}={name}"));
    }
    for (key, field, is_length) in WORDS {
        // what is not used is not said: it may be no number
        let used = match field {
            Field::Most | Field::Decimals => measures,
            Field::TextHeight => measures && typed.text_height().is_ok(),
            _ => !measures || typed.wants_normals(),
        };
        if used {
            add(key, &if is_length { length(field) } else { typed.get(field).to_string() });
        }
    }
    if !measures {
        return line;
    }
    let or_zero = |field: Field| Some(length(field)).filter(|v| !v.is_empty()).unwrap_or_else(|| "0".to_string());
    add("TOLERANCE", &format!("{},{}", or_zero(Field::ToleranceAbove), or_zero(Field::ToleranceBelow)));
    add("ABOVELIMITS", &length(Field::LimitsAbove));
    add("BELOWLIMITS", &length(Field::LimitsBelow));
    add("STEP", &length(Field::Step));
    add("COLORS", typed.scheme.keyword());
    add("REDBELOW", if typed.swap { "YES" } else { "NO" });
    add("UNIT", if typed.millimetres { "MM" } else { "M" });
    line
}

/// Reads a line, its first word the command; `metres` is the length of a
/// drawing unit.
pub fn read(text: &str, metres: f64) -> Result<Line, String> {
    let mut typed = Typed::default();
    let mut line = Line {
        cloud: None,
        surface: None,
        ifc: Vec::new(),
        typed: Typed::default(),
        keep: false,
        report: None,
        scanner: None,
        normals_only: false,
    };
    let mut lengths: Vec<(Field, String)> = Vec::new();
    let mut rest = words(text)?.into_iter().skip(1);
    while let Some(word) = rest.next() {
        let key = word.to_ascii_uppercase();
        let Some(value) = rest.next() else { return Err(format!("{key} needs a value.")) };
        let list = |most: usize| {
            let numbers: Vec<&str> = parts(&value).collect();
            if numbers.is_empty() || numbers.len() > most {
                return Err(format!("{key} is 1 to {most} numbers with commas between them, not \"{value}\"."));
            }
            numbers.iter().try_for_each(|n| number(&key, n).map(|_| ()))?;
            Ok(numbers.join(","))
        };
        match key.as_str() {
            "CLOUD" => line.cloud = Some(value),
            "SURFACE" => line.surface = Some(value),
            "IFC" => line.ifc.push((value, Pick::default())),
            "TYPES" | "NAMES" | "OBJECTS" | "NOT" => {
                let (_, pick) = line.ifc.last_mut().ok_or_else(|| format!("{key} says which objects of an IFC file: put IFC and its name before it."))?;
                pick.hear(&key, &value);
            }
            "MEASURE" => {
                let way = WAYS.iter().find(|(_, k)| k.eq_ignore_ascii_case(&value));
                let ways = WAYS.map(|(_, k)| k).join(", ");
                typed.way = way.ok_or_else(|| format!("MEASURE is one of {ways}, not \"{value}\"."))?.0;
            }
            "CLASSES" if value.eq_ignore_ascii_case(NONE) => typed.classes = Some(BTreeSet::new()),
            "CLASSES" => {
                let classes: Option<BTreeSet<u8>> = parts(&value).map(|c| c.parse().ok()).collect();
                let classes = classes.filter(|c| !c.is_empty());
                typed.classes = Some(classes.ok_or_else(|| format!("CLASSES is a list of class numbers, 0 to 255, not \"{value}\"."))?);
            }
            "CLASSNAME" => {
                let named = value.split_once('=').and_then(|(class, name)| Some((class.trim().parse::<u8>().ok()?, name)));
                let (class, name) = named.ok_or_else(|| format!("CLASSNAME is a class number and its name, as in \"70=lining\", not \"{value}\"."))?;
                typed.name(class, name);
            }
            "TOLERANCE" => {
                let both = list(2)?;
                let (above, below) = both.split_once(',').unwrap_or((&both, &both));
                lengths.push((Field::ToleranceAbove, above.to_string()));
                // its minus may be typed
                lengths.push((Field::ToleranceBelow, below.trim_start_matches('-').to_string()));
            }
            "LIMITS" => {
                let both = list(MANY)?;
                lengths.extend([Field::LimitsAbove, Field::LimitsBelow].map(|field| (field, both.clone())));
            }
            "ABOVELIMITS" => lengths.push((Field::LimitsAbove, list(MANY)?)),
            "BELOWLIMITS" => lengths.push((Field::LimitsBelow, list(MANY)?)),
            "STEP" => lengths.push((Field::Step, list(1)?)),
            "COLORS" => {
                let scheme = Scheme::ALL.into_iter().find(|s| s.keyword().eq_ignore_ascii_case(&value));
                typed.scheme = scheme.ok_or("COLORS is REDBLUE, MOUNTAINDEPTH or BLUEYELLOW.")?;
            }
            "REDBELOW" => typed.swap = yes(&key, &value)?,
            "UNIT" => {
                typed.millimetres = match value.to_ascii_uppercase().as_str() {
                    "MM" => true,
                    "M" => false,
                    _ => return Err(format!("UNIT is M or MM, not \"{value}\".")),
                }
            }
            "KEEP" => line.keep = yes(&key, &value)?,
            "REPORT" => line.report = Some(value),
            "SCANNER" => {
                let at = list(3)?;
                let at: Vec<f64> = at.split(',').filter_map(|v| v.parse().ok()).collect();
                line.scanner = Some(at.try_into().map_err(|_| "SCANNER is x,y,z in the drawing.")?);
            }
            "NORMALSONLY" => line.normals_only = yes(&key, &value)?,
            _ => {
                let known = WORDS.iter().find(|(k, ..)| *k == key);
                let (_, field, is_length) = known.ok_or_else(|| format!("Unknown option \"{word}\"."))?;
                let value = list(1)?;
                typed.facing |= matches!(field, Field::Angle);
                if *is_length {
                    lengths.push((*field, value));
                } else {
                    typed.set(*field, value);
                }
            }
        }
    }
    // the unit may stand behind the distances
    for (field, value) in lengths {
        let shown = scaled(&value, grows(field, metres, typed.millimetres));
        typed.set(field, shown);
    }
    line.typed = typed;
    if line.surface.is_some() && !line.ifc.is_empty() {
        return Err("SURFACE or IFC, not both: a cloud is compared with one of them.".to_string());
    }
    if let Some((name, _)) = line.ifc.iter().find(|(_, pick)| pick.is_empty()) {
        return Err(format!("Which objects of \"{name}\"? Say TYPES, NAMES or OBJECTS; TYPES \"*\" is all of them."));
    }
    Ok(line)
}
