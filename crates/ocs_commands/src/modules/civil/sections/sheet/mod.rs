//! Cross section sheets: the sections drawn on sheets of paper, in
//! millimetres of paper.
//!
//! Each section becomes a cell: its surfaces in their colours, the
//! crossfall written along each segment of one surface, the datum level at
//! the left, thin drop lines down to a table of levels (a row per surface,
//! the offsets and the cut or fill of a pair), and the chainage underneath.
//! The cells are stacked in columns on as many sheets as they need, each
//! sheet with its border, a legend of the surfaces, its title block and its
//! number ("SHEET 3 OF 26"), worked out again on every run.
//!
//! Nothing is drawn here: the caller turns the paths and labels into
//! entities on a layout. Every size is typed by the caller; the spaces
//! between things are fractions or multiples of the typed text height.

pub mod cell;
pub mod fan;
pub mod layout;
pub mod marks;
pub mod table;

#[cfg(test)]
mod marks_tests;
#[cfg(test)]
mod tests;

/// How one surface is shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Style {
    pub name: String,
    /// What its table row and the legend call it; its name when none.
    pub label: Option<String>,
    /// AutoCAD colour index.
    pub colour: i16,
    /// Its line is drawn in the section.
    pub drawn: bool,
    /// It has a row of levels in the table.
    pub row: bool,
    /// The table has a column at each of its own corners.
    pub corners: bool,
    /// Its strings are the lines its definition was built from.
    pub strings: bool,
    /// Its strings are the lines on these layers (a surface of triangles
    /// only keeps no lines of its own).
    pub string_layers: Vec<String>,
}

impl Style {
    /// What its row and the legend call it.
    pub fn shown(&self) -> &str {
        self.label.as_deref().filter(|l| !l.trim().is_empty()).unwrap_or(&self.name)
    }

    /// It has strings.
    pub fn has_strings(&self) -> bool {
        self.strings || !self.string_layers.is_empty()
    }
}

/// What a string is written by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StringText {
    Name,
    Description,
}

/// Where a string's text goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StringPlace {
    /// A row at the top of the table, over the string's column.
    Table,
    /// Over the section, joined to the crossing by a leader.
    Section,
}

/// Table columns at the strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StringColumns {
    No,
    /// Beside those of the interval and the corners.
    Yes,
    /// The only columns.
    Only,
}

/// How the strings are shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Strings {
    pub text: StringText,
    pub place: StringPlace,
    pub columns: StringColumns,
    /// A string further than this from its surface where it crosses is said.
    pub check: Option<f64>,
}

/// What the sheets look like. Lengths on paper are in millimetres.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    /// Width and height of the paper.
    pub paper: [f64; 2],
    /// From the paper's edge to the border.
    pub margin: f64,
    /// Height kept for the title block along the foot, inside the border.
    pub title_height: f64,
    /// Horizontal scale: 1 to `scale`.
    pub scale: f64,
    /// Levels are drawn this many times larger than offsets.
    pub exaggeration: f64,
    /// Columns of sections on a sheet.
    pub columns: usize,
    /// From a column's left side to the centre line of its sections.
    pub centre: f64,
    /// Table columns at every multiple of this offset.
    pub interval: Option<f64>,
    /// Table columns closer than this, across in metres, are one: a column
    /// of the interval stays, a corner goes.
    pub merge: f64,
    /// Decimals of levels, offsets and differences.
    pub decimals: usize,
    /// Decimals of crossfalls.
    pub slope_decimals: usize,
    /// Height of the text.
    pub text: f64,
    /// The datum is the lowest level rounded down to a multiple of this.
    pub datum_step: f64,
    /// Crossfalls steeper than this percentage are written as 1:x.
    pub steep: f64,
    /// The surfaces, in the order of the table's rows.
    pub styles: Vec<Style>,
    /// Base and design of the cut and fill row.
    pub pair: Option<(String, String)>,
    /// The surface whose crossfalls are written.
    pub crossfall: Option<String>,
    /// The number of the first sheet.
    pub first: usize,
    /// The total written on each sheet; the set's own last number when none.
    pub total: Option<usize>,
    /// Written on every sheet by the title.
    pub note: String,
    /// How the strings are shown; none for no strings.
    pub strings: Option<Strings>,
}

impl Spec {
    /// Millimetres of paper per metre across.
    pub fn across(&self) -> f64 {
        1000.0 / self.scale
    }

    /// Millimetres of paper per metre up.
    pub fn up(&self) -> f64 {
        self.across() * self.exaggeration
    }

    /// Says what is wrong with the settings.
    pub fn check(&self) -> Result<(), String> {
        let positive = |name: &str, v: f64| if v.is_finite() && v > 0.0 { Ok(()) } else { Err(crate::tf!("{} must be more than zero.", name).into_owned()) };
        positive("PAPER", self.paper[0])?;
        positive("PAPER", self.paper[1])?;
        positive("SCALE", self.scale)?;
        positive("EXAGGERATION", self.exaggeration)?;
        positive("TEXT", self.text)?;
        positive("DATUM", self.datum_step)?;
        if self.crossfall.is_some() {
            positive("STEEP", self.steep)?;
        }
        if !(self.margin.is_finite() && self.margin >= 0.0 && self.title_height.is_finite() && self.title_height >= 0.0) {
            return Err(crate::t!("The margin and the title block height are zero or more.").into_owned());
        }
        if self.columns == 0 {
            return Err(crate::t!("A sheet has one column of sections or more.").into_owned());
        }
        if let Some(i) = self.interval {
            positive("TABLE", i)?;
        }
        if !(self.merge.is_finite() && self.merge >= 0.0) {
            return Err(crate::tf!("{} is zero or more.", "MERGE").into_owned());
        }
        let at_strings = self.strings.as_ref().is_some_and(|s| s.columns != StringColumns::No);
        if self.interval.is_none() && !self.styles.iter().any(|s| s.corners) && !at_strings {
            return Err(crate::t!("Give the table an interval, its columns at the corners, or both.").into_owned());
        }
        if let Some(s) = &self.strings {
            if !self.styles.iter().any(Style::has_strings) {
                return Err(crate::t!("Strings are shown for a surface that has them: tick its strings or pick their layers.").into_owned());
            }
            if s.place == StringPlace::Table && s.columns == StringColumns::No {
                return Err(crate::t!("Strings written in the table need their table columns.").into_owned());
            }
            if let Some(c) = s.check {
                positive("STRINGCHECK", c)?;
            }
        } else if self.styles.iter().any(Style::has_strings) {
            return Err(crate::t!("Say how the strings are shown: their text, where it goes and their table columns.").into_owned());
        }
        if self.styles.is_empty() {
            return Err(crate::t!("Name the surfaces to draw.").into_owned());
        }
        let known = |name: &str| self.styles.iter().any(|s| s.name.eq_ignore_ascii_case(name));
        for name in self.pair.iter().flat_map(|(a, b)| [a, b]).chain(self.crossfall.iter()) {
            if !known(name) {
                return Err(crate::tf!("Surface \"{}\" is not among the surfaces of the sheets.", name).into_owned());
            }
        }
        if self.first == 0 {
            return Err(crate::t!("The first sheet number is 1 or more.").into_owned());
        }
        Ok(())
    }
}

/// What a path is, for its layer and line weight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Border,
    Title,
    Surface,
    Datum,
    /// The thin lines from the section down to the table, and the leaders
    /// to texts moved aside.
    Drop,
    Table,
    /// Pipes, services and bodies cut by the section, and the marks of
    /// strings.
    Crossing,
}

/// A line on paper.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub points: Vec<[f64; 2]>,
    pub colour: Option<i16>,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Centre,
    Right,
}

/// A text on paper. `at` is its bottom left, bottom centre or bottom right
/// before it is turned by `rotation` (radians, anticlockwise).
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub at: [f64; 2],
    pub height: f64,
    pub rotation: f64,
    pub text: String,
    pub colour: Option<i16>,
    pub align: Align,
}

/// How long a text is taken to be: the drawn width only has to keep texts
/// apart, so letters are taken as this many heights wide.
pub const LETTER: f64 = 0.8;

pub fn length(text: &str, height: f64) -> f64 {
    text.chars().count() as f64 * height * LETTER
}

/// `value` with `decimals`, never "-0.00".
pub fn fixed(value: f64, decimals: usize) -> String {
    let s = format!("{value:.decimals$}");
    if s.starts_with('-') && s[1..].chars().all(|c| c == '0' || c == '.') { s[1..].to_string() } else { s }
}

/// The typed note of each section, by the chainage it was typed at, and
/// what was said of notes at a chainage with no section. `shown` are the
/// sections' chainages as read on the alignment; a note belongs to the one
/// that reads the same to `decimals`.
pub fn notes_at(shown: &[f64], notes: &[(f64, String)], decimals: usize) -> (Vec<Option<String>>, Vec<String>) {
    let close = 0.5 * 10f64.powi(-(decimals as i32));
    let mut out: Vec<Option<String>> = vec![None; shown.len()];
    let mut said = Vec::new();
    for (at, text) in notes {
        match shown.iter().position(|s| (s - at).abs() < close) {
            Some(k) => {
                out[k] = Some(match out[k].take() {
                    Some(before) => format!("{before} {text}"),
                    None => text.clone(),
                })
            }
            None => said.push(crate::tf!("No section at chainage {}: its note \"{}\" is not shown.", fixed(*at, decimals), text).into_owned()),
        }
    }
    (out, said)
}
