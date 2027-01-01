//! A strip of a corridor that carries on at the slope between two strings.
//!
//! The corridor's record has no place for this, so it is kept beside the
//! record, in extended data on the corridor under an application of its own
//! (#5845): a version, then for each rule its baseline and region, the
//! subassembly and the two strings, the last three as handles (group 1005)
//! so they are followed when the drawing is copied into another one. Another
//! program opens the corridor and shows the sections as they were saved; if
//! it rebuilds the corridor, the strip goes back to the assembly's own slope.

use std::hash::{Hash, Hasher};

use document::classes::aec::civil::CorridorDefinition;
use document::xdata::{ExtendedData, XDataValue};
use document::{Document, EntityType, Handle};

/// The application the rules are kept under.
pub const APP: &str = "OCS_CORRIDOR_CROSSFALL";

/// The version written. Another is left alone: neither read nor written.
const VERSION: i16 = 1;

/// A subassembly of a region whose top takes the slope between two strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Crossfall {
    pub baseline: usize,
    pub region: usize,
    pub subassembly: u64,
    pub lines: [u64; 2],
}

/// The rules of a corridor are kept in a version this program does not
/// know, and are left as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unknown;

/// The rules `data` holds: none without the application's record.
pub fn read(data: &ExtendedData) -> Result<Vec<Crossfall>, Unknown> {
    let Some(record) = data.get_record(APP) else {
        return Ok(Vec::new());
    };
    let [XDataValue::Integer16(VERSION), rest @ ..] = record.values.as_slice() else {
        return Err(Unknown);
    };
    let index = |v: &XDataValue| match v {
        XDataValue::Integer16(n) => usize::try_from(*n).ok(),
        _ => None,
    };
    let handle = |v: &XDataValue| match v {
        XDataValue::Handle(h) if !h.is_null() => Some(h.value()),
        _ => None,
    };
    let rules = rest.chunks(5).map(|r| match r {
        [b, region, part, first, second] => Some(Crossfall {
            baseline: index(b)?,
            region: index(region)?,
            subassembly: handle(part)?,
            lines: [handle(first)?, handle(second)?],
        }),
        _ => None,
    });
    rules.collect::<Option<Vec<_>>>().ok_or(Unknown)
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

/// A number that tells the rules of the corridor `entity` from other rules.
pub fn print(rules: &[Crossfall]) -> u64 {
    let mut hasher = rustc_hash::FxHasher::default();
    rules.hash(&mut hasher);
    hasher.finish()
}

/// The record's values for `rules`; `None` for no rule.
fn values(rules: &[Crossfall]) -> Option<Vec<XDataValue>> {
    if rules.is_empty() {
        return None;
    }
    let mut out = vec![XDataValue::Integer16(VERSION)];
    for r in rules {
        let at = |n: usize| XDataValue::Integer16(i16::try_from(n).unwrap_or(i16::MAX));
        out.extend([at(r.baseline), at(r.region)]);
        out.extend([r.subassembly, r.lines[0], r.lines[1]].map(|h| XDataValue::Handle(Handle::new(h))));
    }
    Some(out)
}

/// Writes `rules` on the corridor `handle`; no rule takes the record away.
/// Refused, with the corridor as it was, when its rules are kept in a version
/// this program does not know.
pub fn set(document: &mut Document, handle: Handle, rules: &[Crossfall]) -> Result<(), Unknown> {
    let entity = document.get_entity(handle).ok_or(Unknown)?;
    read(&entity.common().extended_data)?;
    let mut rules = rules.to_vec();
    rules.sort_by_key(|r| (r.baseline, r.region, r.subassembly));
    rules.dedup_by_key(|r| (r.baseline, r.region, r.subassembly));
    super::dispatch::set_entity_xdata(document, handle, APP, values(&rules));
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
