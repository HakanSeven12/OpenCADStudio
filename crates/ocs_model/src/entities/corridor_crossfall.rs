//! A strip of a corridor that carries on at the slope between two strings,
//! and what the lines a corridor follows are called.
//!
//! The corridor's record has no place for this, so it is kept beside the
//! record, in extended data on the corridor under an application of its own
//! (#5845): a version, then for each rule its baseline and region, the
//! subassembly and the two strings, the last three as handles (group 1005)
//! so they are followed when the drawing is copied into another one. Another
//! program opens the corridor and shows the sections as they were saved; if
//! it rebuilds the corridor, the strip goes back to the assembly's own slope.
//!
//! The second version puts the number of rules before them, and after them,
//! for each line the corridor follows (a target or a string of a rule), its
//! handle and what it was known by: its name, its string name or its layer.
//! When the line is gone, a line known by the same can be offered in its
//! place (see [`super::corridor_gone`]).

use std::hash::{Hash, Hasher};

use document::classes::aec::civil::{CorridorDefinition, TargetKind};
use document::entities::ExtendedEntityData;
use document::xdata::{ExtendedData, XDataValue};
use document::{Document, EntityType, Handle};

/// The application the rules are kept under.
pub const APP: &str = "OCS_CORRIDOR_CROSSFALL";

/// The version written. The first is read too; another is left alone:
/// neither read nor written.
const VERSION: i16 = 2;

/// A subassembly of a region whose top takes the slope between two strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Crossfall {
    pub baseline: usize,
    pub region: usize,
    pub subassembly: u64,
    pub lines: [u64; 2],
}

/// What a line was known by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum How {
    /// The name of a civil object: a feature line, an alignment.
    Name,
    /// The string name a line carries (see [`super::string_name`]).
    StringName,
    /// Its layer, for a line with no name.
    Layer,
}

/// What a line a corridor follows was known by.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Named {
    pub how: How,
    pub text: String,
}

/// What `entity` is known by: its name, its string name, else its layer.
/// `None` for a line with neither on layer 0, which tells nothing.
pub fn name_of(entity: &EntityType) -> Option<Named> {
    if let EntityType::Extended(x) = entity {
        if let ExtendedEntityData::Civil(data) = &x.data {
            return super::corridor::name(data).map(|text| Named { how: How::Name, text });
        }
    }
    let common = entity.common();
    if let Some(text) = super::string_name::of(&common.extended_data) {
        return Some(Named { how: How::StringName, text: text.to_string() });
    }
    let layer = common.layer.trim();
    (!layer.is_empty() && layer != "0").then(|| Named { how: How::Layer, text: layer.to_string() })
}

/// The rules of a corridor are kept in a version this program does not
/// know, and are left as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unknown;

/// The rules `data` holds: none without the application's record.
pub fn read(data: &ExtendedData) -> Result<Vec<Crossfall>, Unknown> {
    read_all(data).map(|(rules, _)| rules)
}

/// The rules `data` holds and the names of the lines its corridor follows.
pub fn read_all(data: &ExtendedData) -> Result<(Vec<Crossfall>, Vec<(u64, Named)>), Unknown> {
    let Some(record) = data.get_record(APP) else {
        return Ok((Vec::new(), Vec::new()));
    };
    let index = |v: &XDataValue| match v {
        XDataValue::Integer16(n) => usize::try_from(*n).ok(),
        _ => None,
    };
    let handle = |v: &XDataValue| match v {
        XDataValue::Handle(h) if !h.is_null() => Some(h.value()),
        _ => None,
    };
    let (rules, names) = match record.values.as_slice() {
        [XDataValue::Integer16(1), rest @ ..] => (rest, &[][..]),
        [XDataValue::Integer16(VERSION), count, rest @ ..] => {
            let count = index(count).and_then(|n| n.checked_mul(5)).filter(|n| *n <= rest.len()).ok_or(Unknown)?;
            rest.split_at(count)
        }
        _ => return Err(Unknown),
    };
    if rules.len() % 5 != 0 || names.len() % 3 != 0 {
        return Err(Unknown);
    }
    let rules = rules.chunks(5).map(|r| match r {
        [b, region, part, first, second] => Some(Crossfall {
            baseline: index(b)?,
            region: index(region)?,
            subassembly: handle(part)?,
            lines: [handle(first)?, handle(second)?],
        }),
        _ => None,
    });
    let names = names.chunks(3).map(|n| match n {
        [line, XDataValue::Integer16(how), XDataValue::String(text)] => {
            let how = [How::Name, How::StringName, How::Layer].get(usize::try_from(*how).ok()?).copied()?;
            Some((handle(line)?, Named { how, text: text.clone() }))
        }
        _ => None,
    });
    let rules = rules.collect::<Option<Vec<_>>>().ok_or(Unknown)?;
    Ok((rules, names.collect::<Option<Vec<_>>>().ok_or(Unknown)?))
}

/// The rules of the corridor `entity`; none where they are kept in a version
/// this program does not know.
pub fn of(entity: &EntityType) -> Vec<Crossfall> {
    read(&entity.common().extended_data).unwrap_or_default()
}

/// The rules of the corridor `handle`.
pub fn of_handle(document: &Document, handle: u64) -> Vec<Crossfall> {
    document.get_entity(Handle::new(handle)).map(of).unwrap_or_default()
}

/// The names kept of the lines the corridor `handle` follows.
pub fn names_of_handle(document: &Document, handle: u64) -> Vec<(u64, Named)> {
    let entity = document.get_entity(Handle::new(handle));
    entity.and_then(|e| read_all(&e.common().extended_data).ok()).map(|(_, names)| names).unwrap_or_default()
}

/// A number that tells the rules of the corridor `entity` from other rules.
pub fn print(rules: &[Crossfall]) -> u64 {
    let mut hasher = rustc_hash::FxHasher::default();
    rules.hash(&mut hasher);
    hasher.finish()
}

/// The record's values for `rules` and `names`; `None` for neither.
fn values(rules: &[Crossfall], names: &[(u64, Named)]) -> Option<Vec<XDataValue>> {
    if rules.is_empty() && names.is_empty() {
        return None;
    }
    let at = |n: usize| XDataValue::Integer16(i16::try_from(n).unwrap_or(i16::MAX));
    let mut out = vec![XDataValue::Integer16(VERSION), at(rules.len())];
    for r in rules {
        out.extend([at(r.baseline), at(r.region)]);
        out.extend([r.subassembly, r.lines[0], r.lines[1]].map(|h| XDataValue::Handle(Handle::new(h))));
    }
    for (line, named) in names {
        let how = match named.how {
            How::Name => 0,
            How::StringName => 1,
            How::Layer => 2,
        };
        out.extend([XDataValue::Handle(Handle::new(*line)), at(how), XDataValue::String(named.text.clone())]);
    }
    Some(out)
}

/// The lines the corridor of `definition` with the rules `rules` follows,
/// each once, as they first come. A null handle, a target not set, is none.
pub fn lines_of(definition: &CorridorDefinition, rules: &[Crossfall]) -> Vec<u64> {
    let targets = definition.baselines.iter().flat_map(|b| &b.regions).flat_map(|r| &r.targets);
    let lines = targets.filter(|t| t.kind != TargetKind::Surface).flat_map(|t| t.objects.iter().copied());
    let mut out: Vec<u64> = Vec::new();
    for line in lines.chain(rules.iter().flat_map(|r| r.lines)) {
        if line != 0 && !out.contains(&line) {
            out.push(line);
        }
    }
    out
}

/// Writes `rules` on the corridor `handle`, with the names of the lines it
/// follows: each line there by what it is known by now, one that is gone by
/// the name kept of it. No rule and no name take the record away. Refused,
/// with the corridor as it was, when its rules are kept in a version this
/// program does not know.
pub fn set(document: &mut Document, handle: Handle, rules: &[Crossfall]) -> Result<(), Unknown> {
    let entity = document.get_entity(handle).ok_or(Unknown)?;
    let (_, kept) = read_all(&entity.common().extended_data)?;
    let mut rules = rules.to_vec();
    rules.sort_by_key(|r| (r.baseline, r.region, r.subassembly));
    rules.dedup_by_key(|r| (r.baseline, r.region, r.subassembly));
    let definition = super::corridor_edit::definition(document, handle);
    let lines = definition.map(|d| lines_of(&d, &rules)).unwrap_or_default();
    let names: Vec<(u64, Named)> = lines
        .into_iter()
        .filter_map(|line| match document.get_entity(Handle::new(line)) {
            Some(e) => name_of(e).map(|n| (line, n)),
            None => kept.iter().find(|k| k.0 == line).cloned(),
        })
        .collect();
    let values = values(&rules, &names);
    let now = document.get_entity(handle).and_then(|e| e.common().extended_data.get_record(APP)).map(|r| r.values.clone());
    if now != values {
        super::dispatch::set_entity_xdata(document, handle, APP, values);
    }
    Ok(())
}

/// The rules of a corridor whose definition went from `old` to `new`. A
/// region keeps the rules of the region it was, or of the one it was cut
/// from: on the same baseline and alignment, with the same assembly, over
/// stations that overlap, the one that overlaps most. A region removed takes
/// its rules with it, and so does one given another assembly, as its targets
/// go.
pub fn follow(old: &CorridorDefinition, new: &CorridorDefinition, rules: &[Crossfall]) -> Vec<Crossfall> {
    let mut out = Vec::new();
    for (b, line) in new.baselines.iter().enumerate() {
        let Some(was) = old.baselines.get(b).filter(|w| w.alignment == line.alignment) else {
            continue;
        };
        for (r, region) in line.regions.iter().enumerate() {
            let overlap = |o: &document::classes::aec::civil::CorridorRegion| region.end.min(o.end) - region.start.max(o.start);
            let parts = rules.iter().filter(|c| c.baseline == b).filter_map(|c| {
                let from = was.regions.get(c.region).filter(|o| o.assembly == region.assembly && overlap(o) > 0.0)?;
                Some((overlap(from), c))
            });
            let mut best: Vec<(f64, &Crossfall)> = Vec::new();
            for (by, c) in parts {
                match best.iter_mut().find(|(_, k)| k.subassembly == c.subassembly) {
                    Some(kept) if kept.0 < by => *kept = (by, c),
                    Some(_) => {}
                    None => best.push((by, c)),
                }
            }
            out.extend(best.into_iter().map(|(_, c)| Crossfall { baseline: b, region: r, ..*c }));
        }
    }
    out
}

#[cfg(test)]
#[path = "corridor_crossfall_tests.rs"]
mod tests;
