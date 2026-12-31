//! What the user types and chooses. Nothing is decided out of sight: a number
//! that has no usual value starts empty and is asked for, and the others are
//! shown with the value they start with.

use std::collections::{BTreeMap, BTreeSet};

use document::xdata::XDataValue;
use document::{Document, Handle};
pub use ocs_cloud_align::compare::Way;
use ocs_cloud_align::compare::{CompareOptions, NormalOptions};

use super::objects::Pick;
use super::APP;
use crate::modules::civil::cutfill_map::{Request, Scheme};

/// A field the user types in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// The greatest distance.
    Most,
    /// How far a face may look away from the cloud's normal.
    Angle,
    Radius,
    Spacing,
    MeanRadius,
    LeastPlaces,
    Thickness,
    Breadth,
    ToleranceAbove,
    ToleranceBelow,
    LimitsAbove,
    LimitsBelow,
    Step,
    Decimals,
    TextHeight,
}

impl Field {
    pub const ALL: [Field; 15] = [
        Field::Most,
        Field::Angle,
        Field::Radius,
        Field::Spacing,
        Field::MeanRadius,
        Field::LeastPlaces,
        Field::Thickness,
        Field::Breadth,
        Field::ToleranceAbove,
        Field::ToleranceBelow,
        Field::LimitsAbove,
        Field::LimitsBelow,
        Field::Step,
        Field::Decimals,
        Field::TextHeight,
    ];

    /// The name in the drawing.
    fn key(self) -> &'static str {
        match self {
            Field::Most => "MOST",
            Field::Angle => "ANGLE",
            Field::Radius => "RADIUS",
            Field::Spacing => "SPACING",
            Field::MeanRadius => "MEANRADIUS",
            Field::LeastPlaces => "PLACES",
            Field::Thickness => "THICKNESS",
            Field::Breadth => "BREADTH",
            Field::ToleranceAbove => "TOLABOVE",
            Field::ToleranceBelow => "TOLBELOW",
            Field::LimitsAbove => "LIMITSABOVE",
            Field::LimitsBelow => "LIMITSBELOW",
            Field::Step => "STEP",
            Field::Decimals => "DECIMALS",
            Field::TextHeight => "HEIGHT",
        }
    }

    /// Typed as a distance in the unit the distances are shown in, as the
    /// cut/fill map has it. The other lengths are metres.
    pub fn in_shown_unit(self) -> bool {
        matches!(self, Field::ToleranceAbove | Field::ToleranceBelow | Field::LimitsAbove | Field::LimitsBelow | Field::Step)
    }

    /// Changes how the distances are shown, not what they are.
    pub fn of_colours(self) -> bool {
        self.in_shown_unit() || matches!(self, Field::Decimals | Field::TextHeight)
    }
}

/// What does not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrong {
    /// A number is asked for here.
    Missing(Field),
    /// Not a number this field can have.
    Number(Field),
    /// A limit inside its side's tolerance.
    Limits(Field),
    /// More limits than colours can be told apart.
    TooMany(Field),
    /// A step so small that it gives too many colours.
    SmallStep,
    /// So large beside the distance between the places that each patch would
    /// hold far too many of them.
    Crowded(Field),
}

/// The most limits on one side: those of the cut/fill map.
const MOST_LIMITS: usize = 30;

/// The shortest distance between places, in metres. Every place has a number
/// for each axis, and with this one they last for 200 km.
const LEAST_SPACING: f64 = 0.0001;

/// The most places along a radius: the memory for a patch grows with it.
const MOST_ALONG: f64 = 100.0;

/// The tallest text of the legend, in drawing units.
const MOST_HEIGHT: f64 = 1e6;

/// What a drawing keeps of the design a cloud was compared with.
#[derive(Clone, Debug, PartialEq)]
pub enum Kept {
    Surface(Handle),
    /// IFC references with the objects chosen of each.
    Objects(Vec<(Handle, Pick)>),
}

/// Begins what is kept of one IFC reference.
const IFC: &str = "IFC=";

/// The most bytes kept on a cloud: an object of a drawing holds 16 KB for all
/// applications together.
const MOST_KEPT: usize = 14_000;

/// Everything typed and chosen, as typed.
#[derive(Clone, Debug, PartialEq)]
pub struct Typed {
    pub way: Way,
    /// Only faces that look the way the cloud does count.
    pub facing: bool,
    pub scheme: Scheme,
    /// Red and blue the other way round.
    pub swap: bool,
    pub millimetres: bool,
    /// The classes compared; none chosen: all of them.
    pub classes: Option<BTreeSet<u8>>,
    /// The user's names of classes.
    pub names: BTreeMap<u8, String>,
    fields: [String; Field::ALL.len()],
}

impl Default for Typed {
    fn default() -> Self {
        let start = |field: &Field| {
            let value = match field {
                Field::Angle => "45",
                Field::LeastPlaces => "10",
                Field::Thickness | Field::Breadth => "20",
                _ => "",
            };
            value.to_string()
        };
        Self {
            way: Way::Square,
            facing: false,
            scheme: Scheme::RedBlue,
            swap: false,
            millimetres: true,
            classes: None,
            names: BTreeMap::new(),
            fields: Field::ALL.each_ref().map(start),
        }
    }
}

pub(super) const WAYS: [(Way, &str); 3] = [(Way::Square, "SQUARE"), (Way::AlongNormal, "NORMAL"), (Way::Height, "HEIGHT")];

/// The usual name of a LAS class.
pub fn usual_name(class: u8) -> Option<&'static str> {
    Some(match class {
        0 => "never classified",
        1 => "not classified",
        2 => "ground",
        3 => "low vegetation",
        4 => "medium vegetation",
        5 => "high vegetation",
        6 => "building",
        7 => "low noise",
        9 => "water",
        10 => "rail",
        11 => "road surface",
        17 => "bridge deck",
        18 => "high noise",
        _ => return None,
    })
}

/// The number of a class with its name: the user's, else the usual one.
pub fn class_text(class: u8, names: &BTreeMap<u8, String>) -> String {
    let name = names.get(&class).map(String::as_str).or(usual_name(class));
    name.map_or_else(|| class.to_string(), |name| format!("{class} {name}"))
}

/// The most letters of a class's name: 192 names fit on a cloud.
const LONGEST_NAME: usize = 40;

pub(super) fn parts(text: &str) -> impl Iterator<Item = &str> {
    text.split([',', ' ', ';']).filter(|p| !p.is_empty())
}

/// The numbers of `text` times `factor`; text that is not numbers stays.
pub(super) fn scaled(text: &str, factor: f64) -> String {
    let numbers: Option<Vec<String>> = parts(text)
        .map(|p| p.parse::<f64>().ok().map(|v| format!("{:.11e}", v * factor).parse::<f64>().unwrap_or(v * factor).to_string()))
        .collect();
    numbers.map_or_else(|| text.to_string(), |n| n.join(", "))
}

/// The most bytes of a string of XDATA.
const STRING: usize = 255;

/// The strings that keep `value` under `key`: `KEY=…`, and `KEY+=…` for each
/// that goes on with it.
fn strings(key: &str, value: &str) -> Vec<String> {
    // a DWG from before 2007 writes a letter it has no code for as \U+03A9, and
    // a backslash too
    let bytes = |c: char| if c.is_ascii() && c != '\\' { 1 } else { 7 * c.len_utf16() };
    let mut all = Vec::new();
    let mut now = format!("{key}=");
    let mut left = STRING - now.len();
    for c in value.chars() {
        if bytes(c) > left {
            all.push(std::mem::replace(&mut now, format!("{key}+=")));
            left = STRING - now.len();
        }
        now.push(c);
        left -= bytes(c);
    }
    all.push(now);
    all
}

/// What [`strings`] made, by its keys.
fn joined<'a>(strings: impl Iterator<Item = &'a str>) -> Vec<(&'a str, String)> {
    let mut all: Vec<(&str, String)> = Vec::new();
    for (key, value) in strings.filter_map(|s| s.split_once('=')) {
        match (key.strip_suffix('+'), all.last_mut()) {
            (Some(key), Some((before, whole))) if key == *before => whole.push_str(value),
            _ => all.push((key, value.to_string())),
        }
    }
    all
}

impl Typed {
    pub fn get(&self, field: Field) -> &str {
        &self.fields[field as usize]
    }

    pub fn set(&mut self, field: Field, value: String) {
        self.fields[field as usize] = value;
    }

    /// Takes a class in or leaves it out; `present` are those the cloud has.
    /// With all of them in, a class that comes later is in too.
    pub fn tick(&mut self, class: u8, present: &[u8]) {
        let mut only = self.classes.take().unwrap_or_else(|| present.iter().copied().collect());
        if !only.remove(&class) {
            only.insert(class);
        }
        self.classes = (!present.iter().all(|c| only.contains(c))).then_some(only);
    }

    /// Names a class; an empty name takes it away.
    pub fn name(&mut self, class: u8, name: &str) {
        let name: String = name.chars().filter(|c| !c.is_control()).take(LONGEST_NAME).collect();
        if name.trim().is_empty() {
            self.names.remove(&class);
        } else {
            self.names.insert(class, name);
        }
    }

    /// Changes the unit the distances are shown in; what is typed stays the
    /// same length.
    pub fn show_in(&mut self, millimetres: bool) {
        if self.millimetres == millimetres {
            return;
        }
        self.millimetres = millimetres;
        let factor = if millimetres { 1000.0 } else { 0.001 };
        for field in Field::ALL.into_iter().filter(|f| f.in_shown_unit()) {
            self.set(field, scaled(self.get(field), factor));
        }
    }

    /// Whether this way of measuring uses the cloud's normals.
    pub fn wants_normals(&self) -> bool {
        self.way == Way::AlongNormal || self.facing
    }

    fn number(&self, field: Field) -> Result<Option<f64>, Wrong> {
        let text = self.get(field).trim();
        if text.is_empty() {
            return Ok(None);
        }
        text.parse::<f64>().ok().filter(|v| v.is_finite()).map(Some).ok_or(Wrong::Number(field))
    }

    /// A number above zero, and not above `most`.
    fn positive(&self, field: Field, most: f64) -> Result<Option<f64>, Wrong> {
        match self.number(field)? {
            Some(v) if v <= 0.0 || v > most => Err(Wrong::Number(field)),
            v => Ok(v),
        }
    }

    fn asked(&self, field: Field, most: f64) -> Result<f64, Wrong> {
        self.positive(field, most)?.ok_or(Wrong::Missing(field))
    }

    /// The spacing used when none is typed: a tenth of the radius.
    pub fn proposed_spacing(&self) -> Option<f64> {
        self.positive(Field::Radius, f64::MAX).ok().flatten().map(|r| r / 10.0)
    }

    /// The radius of the mean used when none is typed: half that of the normal.
    pub fn proposed_mean_radius(&self) -> Option<f64> {
        self.positive(Field::Radius, f64::MAX).ok().flatten().map(|r| r / 2.0)
    }

    /// How normals are worked out.
    pub fn normals(&self) -> Result<NormalOptions, Wrong> {
        let radius = self.asked(Field::Radius, f64::MAX)?;
        let spacing = self.positive(Field::Spacing, radius)?.unwrap_or(radius / 10.0);
        let mean_radius = self.positive(Field::MeanRadius, f64::MAX)?.unwrap_or(radius / 2.0);
        if spacing < LEAST_SPACING {
            return Err(Wrong::Number(if self.get(Field::Spacing).trim().is_empty() { Field::Radius } else { Field::Spacing }));
        }
        for (field, r) in [(Field::Radius, radius), (Field::MeanRadius, mean_radius)] {
            if r > spacing * MOST_ALONG {
                return Err(Wrong::Crowded(field));
            }
        }
        let least = self.asked(Field::LeastPlaces, 1e6)?;
        if least.fract() != 0.0 || least < 3.0 {
            return Err(Wrong::Number(Field::LeastPlaces));
        }
        Ok(NormalOptions {
            spacing,
            radius,
            mean_radius,
            least_places: least as usize,
            most_thickness: self.asked(Field::Thickness, 100.0)? / 100.0,
            least_breadth: self.asked(Field::Breadth, 100.0)? / 100.0,
        })
    }

    /// How the distances are measured, in metres and radians.
    pub fn measuring(&self) -> Result<CompareOptions, Wrong> {
        let most = self.asked(Field::Most, f64::MAX)?;
        let (facing, normals) = if self.wants_normals() {
            // a right angle and more is no angle between two lines
            let angle = self.asked(Field::Angle, 90.0)?;
            (Some(angle.to_radians()), Some(self.normals()?))
        } else {
            (None, None)
        };
        Ok(CompareOptions { way: self.way, most, facing, normals })
    }

    fn limits(&self, field: Field, tolerance: f64, metres: f64) -> Result<Vec<f64>, Wrong> {
        let numbers: Option<Vec<f64>> = parts(self.get(field)).map(|p| p.parse::<f64>().ok().filter(|v| v.is_finite() && *v != 0.0)).collect();
        // a sign says which side, and the field says that already
        let mut limits: Vec<f64> = numbers.ok_or(Wrong::Number(field))?.into_iter().map(|v| v.abs() * metres).collect();
        limits.sort_by(f64::total_cmp);
        limits.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        // a limit on the tolerance is the edge of that band already
        limits.retain(|l| (l - tolerance).abs() > 1e-9);
        if limits.iter().any(|l| *l < tolerance) {
            return Err(Wrong::Limits(field));
        }
        if limits.len() > MOST_LIMITS {
            return Err(Wrong::TooMany(field));
        }
        Ok(limits)
    }

    /// The colours as the cut/fill map takes them, in metres. Its difference is
    /// the design less the cloud: cut is where the cloud is above the design.
    pub fn colours(&self) -> Result<Request, Wrong> {
        let metres = if self.millimetres { 0.001 } else { 1.0 };
        let tolerance = |field: Field| match self.number(field)? {
            Some(v) if v < 0.0 => Err(Wrong::Number(field)),
            v => Ok(v.unwrap_or(0.0) * metres),
        };
        let (above, below) = (tolerance(Field::ToleranceAbove)?, tolerance(Field::ToleranceBelow)?);
        let decimals = match self.number(Field::Decimals)? {
            Some(v) if v.fract() != 0.0 || !(0.0..=6.0).contains(&v) => return Err(Wrong::Number(Field::Decimals)),
            v => v.map(|v| v as usize),
        };
        Ok(Request {
            tolerance_down: above,
            tolerance_up: below,
            cut_limits: self.limits(Field::LimitsAbove, above, metres)?,
            fill_limits: self.limits(Field::LimitsBelow, below, metres)?,
            step: self.positive(Field::Step, f64::MAX)?.map(|v| v * metres),
            colors: self.scheme,
            red_high: self.swap,
            millimetres: self.millimetres,
            decimals,
            plus: true,
            ..Request::default()
        })
    }

    /// The height of the legend's text, in drawing units.
    pub fn text_height(&self) -> Result<f64, Wrong> {
        self.asked(Field::TextHeight, MOST_HEIGHT)
    }

    /// Keeps the settings on a cloud. False, and nothing is kept, when it is more
    /// than an object of a drawing can hold.
    pub fn write(&self, design: &Kept, document: &mut Document, cloud: Handle) -> bool {
        let values = self.kept(design, cloud);
        let fits = values.is_some();
        if fits {
            crate::entities::dispatch::set_entity_xdata(document, cloud, APP, values);
        }
        fits
    }

    /// What is kept on a cloud: its handle and that of the surface, or of the
    /// first IFC reference, then the settings, then the IFC objects. None when it
    /// is too much.
    pub fn kept(&self, design: &Kept, cloud: Handle) -> Option<Vec<XDataValue>> {
        let way = WAYS.iter().find(|(way, _)| *way == self.way).map_or("", |(_, key)| key);
        let on = |on: bool| if on { "1" } else { "0" }.to_string();
        let mut lines = vec![
            format!("WAY={way}"),
            format!("FACING={}", on(self.facing)),
            format!("COLORS={}", self.scheme.keyword()),
            format!("SWAP={}", on(self.swap)),
            format!("MM={}", on(self.millimetres)),
        ];
        lines.extend(Field::ALL.iter().flat_map(|f| strings(f.key(), self.get(*f))));
        if let Some(only) = &self.classes {
            lines.push("ONLY=".to_string());
            lines.extend(only.iter().map(|c| format!("CLASS={c}")));
        }
        lines.extend(self.names.iter().flat_map(|(c, name)| strings(&format!("NAME{c}"), name)));
        let first = match design {
            Kept::Surface(surface) => *surface,
            Kept::Objects(picks) => picks.first().map_or(Handle::NULL, |p| p.0),
        };
        let mut values: Vec<XDataValue> = [cloud, first].map(XDataValue::Handle).into_iter().chain(lines.into_iter().map(XDataValue::String)).collect();
        if let Kept::Objects(picks) = design {
            for (insert, pick) in picks {
                values.extend([XDataValue::String(IFC.to_string()), XDataValue::Handle(*insert)]);
                values.extend(pick.say().iter().flat_map(|(key, value)| strings(key, value)).map(XDataValue::String));
            }
        }
        let size: usize = values.iter().map(|v| if let XDataValue::String(s) = v { s.len() + 4 } else { 9 }).sum();
        (size <= MOST_KEPT).then_some(values)
    }

    /// The settings a cloud keeps, and what it was compared with.
    pub fn read(document: &Document, cloud: Handle) -> Option<(Typed, Kept)> {
        let record = document.get_entity(cloud)?.common().extended_data.get_record(APP)?;
        let is_ifc = |v: &XDataValue| matches!(v, XDataValue::String(s) if s == IFC);
        let mut shares = record.values.split(is_ifc);
        let own = shares.next()?;
        let text = |v: &'_ XDataValue| if let XDataValue::String(s) = v { Some(s.clone()) } else { None };
        let handle = |v: &XDataValue| if let XDataValue::Handle(h) = v { Some(*h) } else { None };
        let surface = own.iter().filter_map(handle).nth(1)?;
        let picks: Vec<(Handle, Pick)> = shares
            .filter_map(|share| {
                let mut pick = Pick::default();
                let said: Vec<String> = share.iter().filter_map(text).collect();
                joined(said.iter().map(String::as_str)).iter().for_each(|(key, value)| {
                    pick.hear(key, value);
                });
                Some((share.iter().find_map(handle)?, pick))
            })
            .collect();
        let design = if picks.is_empty() { Kept::Surface(surface) } else { Kept::Objects(picks) };
        let lines: Vec<String> = own.iter().filter_map(text).collect();
        let lines = lines.iter().map(String::as_str);
        let mut typed = Typed::default();
        for (key, value) in joined(lines) {
            let value = value.as_str();
            match key {
                "WAY" => typed.way = WAYS.iter().find(|(_, k)| *k == value).map_or(typed.way, |(way, _)| *way),
                "FACING" => typed.facing = value == "1",
                "COLORS" => typed.scheme = Scheme::ALL.into_iter().find(|s| s.keyword() == value).unwrap_or_default(),
                "SWAP" => typed.swap = value == "1",
                "MM" => typed.millimetres = value == "1",
                "ONLY" => typed.classes = Some(BTreeSet::new()),
                "CLASS" => {
                    if let (Some(only), Ok(class)) = (&mut typed.classes, value.parse()) {
                        only.insert(class);
                    }
                }
                _ => {
                    if let Some(class) = key.strip_prefix("NAME").and_then(|c| c.parse().ok()) {
                        typed.name(class, value);
                    } else if let Some(field) = Field::ALL.into_iter().find(|f| f.key() == key) {
                        typed.set(field, value.to_string());
                    }
                }
            }
        }
        Some((typed, design))
    }
}
