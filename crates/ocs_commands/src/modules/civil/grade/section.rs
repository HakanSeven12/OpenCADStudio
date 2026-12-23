//! The section at a chainage: where every string crosses the line square to
//! the alignment.
//!
//! A string that crosses the line more than once here is followed from the
//! crossing it used at the chainage before, so that the same part of the
//! string is used each time; how many crossings there were is counted. A
//! string that is not here is said so, never guessed at.

use super::alignment::{right_of, Alignment};

use super::error::Error;
use super::geom::PlanLine;
use super::string3d::{Crossing, String3d};

/// The section at one chainage.
#[derive(Clone, Debug)]
pub struct Section {
    /// The chainage the section was taken at.
    pub chainage: f64,
    /// Where the alignment is there.
    pub point: [f64; 2],
    /// The direction the alignment runs there.
    pub direction: [f64; 2],
    /// Where each string is.
    pub strings: Vec<StringSection>,
}

/// Where one string is at a chainage.
#[derive(Clone, Debug)]
pub struct StringSection {
    /// The name of the string.
    pub name: String,
    /// How many times the string crosses the section line here.
    pub crossings: usize,
    /// The crossing that was used; none when the string is not here.
    pub crossing: Option<Crossing>,
    /// Why there is no crossing, when there is none.
    pub missing: Option<String>,
    /// Whether the string has levels. A string without levels gives no
    /// grade and no difference.
    pub levels: bool,
}

impl Section {
    /// Where the string of that name is.
    pub fn find(&self, name: &str) -> Option<&StringSection> {
        self.strings.iter().find(|s| s.name == name)
    }
}

/// The section at `chainage`: where each string crosses the line square to
/// the alignment.
///
/// `previous` is the section at the chainage before, when there is one: a
/// string that crosses the line more than once here follows on from the
/// crossing it used there.
pub fn section<'a, I>(
    alignment: &dyn Alignment,
    strings: I,
    chainage: f64,
    previous: Option<&Section>,
) -> Result<Section, Error>
where
    I: IntoIterator<Item = &'a String3d>,
{
    let Some(point) = alignment.at(chainage) else {
        return Err(Error::Data(format!(
            "there is no alignment at chainage {chainage}"
        )));
    };
    let line = PlanLine::new([point.east, point.north], right_of(point.direction))
        .ok_or_else(|| Error::Data("the alignment has no direction there".into()))?;
    let strings: Vec<&String3d> = strings.into_iter().collect();
    let mut out: Vec<StringSection> = Vec::with_capacity(strings.len());
    for string in strings {
        let crossings = string.crossings(&line);
        let count = crossings.len();
        let crossing = choose(&crossings, previous, &string.name).cloned();
        let missing = if crossing.is_some() {
            None
        } else if count == 0 {
            Some("the string is not at this chainage".to_string())
        } else {
            Some("the string has no crossing here to use".to_string())
        };
        out.push(StringSection {
            name: string.name.clone(),
            crossings: count,
            crossing,
            missing,
            levels: string.levels,
        });
    }
    Ok(Section {
        chainage,
        point: [point.east, point.north],
        direction: point.direction,
        strings: out,
    })
}

/// The crossing to use: the one nearest the crossing used at the chainage
/// before, so that it is the same part of the string; with nothing before
/// it, the one nearest the alignment.
fn choose<'a>(
    crossings: &'a [Crossing],
    previous: Option<&Section>,
    name: &str,
) -> Option<&'a Crossing> {
    let before = previous
        .and_then(|s| s.find(name))
        .and_then(|s| s.crossing.as_ref());
    match before {
        Some(before) => crossings.iter().min_by(|a, c| {
            let da = (a.along - before.along).abs();
            let dc = (c.along - before.along).abs();
            da.partial_cmp(&dc).unwrap_or(std::cmp::Ordering::Equal)
        }),
        None => crossings.iter().min_by(|a, c| {
            let da = a.parameter.abs();
            let dc = c.parameter.abs();
            da.partial_cmp(&dc).unwrap_or(std::cmp::Ordering::Equal)
        }),
    }
}
