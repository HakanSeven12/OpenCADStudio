//! Lines a corridor follows that are gone, and what could take their place.
//!
//! An import that replaces a design line erases the old one and draws a new
//! one: the corridor still names the old handle (#5845). The corridor keeps
//! the shape it was last built with and says which lines went (see
//! [`super::corridor::rebuild_drawn`]); a line known by the same name, string
//! name or layer is offered here. Nothing is put in its place by itself:
//! [`swap`] makes the change the user chose.

use document::classes::aec::civil::{CorridorDefinition, TargetKind};
use document::{Document, Handle};

use super::corridor_crossfall::{self as crossfall, Crossfall, How, Named};

/// What a corridor uses a line for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    /// A width or offset target.
    Width,
    /// An elevation or slope target.
    Level,
    /// A string a strip takes its slope from.
    Crossfall,
}

/// A line the corridor follows that the drawing no longer holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Gone {
    pub handle: u64,
    /// What it was known by, where that was kept.
    pub name: Option<Named>,
    /// Where it was used: baseline, region, subassembly and what for.
    pub uses: Vec<(usize, usize, u64, Use)>,
}

/// A line that could take the place of one gone.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub handle: u64,
    /// Its length in plan.
    pub length: f64,
    /// Its first point.
    pub start: [f64; 3],
    /// Whether it reaches a region the gone line was used in.
    pub reaches: bool,
}

/// A line gone and the lines known by the same.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub gone: Gone,
    /// In the order the drawing holds them.
    pub candidates: Vec<Candidate>,
    /// The one offered: there when exactly one fits. It is not put in.
    pub chosen: Option<u64>,
}

/// The lines the corridor `corridor` follows that are gone, as they first
/// come in its targets and rules.
pub fn gone(document: &Document, corridor: Handle) -> Vec<Gone> {
    gone_known(document, corridor, &[])
}

/// As [`gone`], a line whose name the corridor does not keep named by
/// `known`: what the session saw it known by before it went.
pub fn gone_known(document: &Document, corridor: Handle, known: &[(u64, Named)]) -> Vec<Gone> {
    let Some(definition) = super::corridor_edit::definition(document, corridor) else {
        return Vec::new();
    };
    let rules = crossfall::of_handle(document, corridor.value());
    let names = crossfall::names_of_handle(document, corridor.value());
    let mut out: Vec<Gone> = Vec::new();
    for line in crossfall::lines_of(&definition, &rules) {
        if document.get_entity(Handle::new(line)).is_some() {
            continue;
        }
        let name = names.iter().chain(known).find(|n| n.0 == line).map(|n| n.1.clone());
        out.push(Gone { handle: line, name, uses: uses(&definition, &rules, line) });
    }
    out
}

/// Where the corridor of `definition` and `rules` uses `line`.
fn uses(definition: &CorridorDefinition, rules: &[Crossfall], line: u64) -> Vec<(usize, usize, u64, Use)> {
    let mut out = Vec::new();
    for (b, baseline) in definition.baselines.iter().enumerate() {
        for (r, region) in baseline.regions.iter().enumerate() {
            for t in region.targets.iter().filter(|t| t.objects.contains(&line)) {
                let kind = match t.kind {
                    TargetKind::Offset => Use::Width,
                    TargetKind::Elevation => Use::Level,
                    TargetKind::Surface => continue,
                };
                out.push((b, r, t.subassembly, kind));
            }
        }
    }
    out.extend(rules.iter().filter(|c| c.lines.contains(&line)).map(|c| (c.baseline, c.region, c.subassembly, Use::Crossfall)));
    out
}

/// For each line the corridor `corridor` follows that is gone, the lines
/// known by the same that could take its place: by the same name or string
/// name, or for one known by its layer the lines on that layer; with levels
/// of their own where it was used for levels. None for one whose name was
/// not kept.
pub fn offers(document: &Document, corridor: Handle) -> Vec<Offer> {
    offers_known(document, corridor, &[])
}

/// As [`offers`], with the names `known` as [`gone_known`] takes them.
pub fn offers_known(document: &Document, corridor: Handle, known: &[(u64, Named)]) -> Vec<Offer> {
    let gone = gone_known(document, corridor, known);
    if gone.is_empty() {
        return Vec::new();
    }
    let Some(definition) = super::corridor_edit::definition(document, corridor) else {
        return Vec::new();
    };
    let used: Vec<u64> = crossfall::lines_of(&definition, &crossfall::of_handle(document, corridor.value()));
    gone.into_iter()
        .map(|gone| {
            let candidates = match &gone.name {
                Some(name) => candidates(document, &definition, &gone, name, &used),
                None => Vec::new(),
            };
            let chosen = match candidates.as_slice() {
                [only] => Some(only.handle),
                _ => None,
            };
            Offer { gone, candidates, chosen }
        })
        .collect()
}

fn candidates(document: &Document, definition: &CorridorDefinition, gone: &Gone, name: &Named, used: &[u64]) -> Vec<Candidate> {
    let levels = gone.uses.iter().any(|u| u.3 != Use::Width);
    let over = stretches(document, definition, &gone.uses);
    let mut out = Vec::new();
    for entity in document.model_space_entities() {
        let handle = entity.common().handle.value();
        if used.contains(&handle) {
            continue;
        }
        let fits = match name.how {
            How::Layer => entity.common().layer.trim() == name.text,
            How::Name | How::StringName => crossfall::name_of(entity).is_some_and(|n| n.how != How::Layer && n.text == name.text),
        };
        if !fits {
            continue;
        }
        let Some(seen) = super::corridor_site::seen(document, entity) else { continue };
        if levels && !seen.levels {
            continue;
        }
        out.push(Candidate { handle, length: seen.length, start: seen.start, reaches: reaches(&seen, &over) });
    }
    out
}

/// The line `line`, picked to take the place of the gone line `gone` of the
/// corridor `corridor`, told as an offered one is; `None` for an object that
/// is no line a corridor can follow.
pub fn picked(document: &Document, corridor: Handle, gone: u64, line: u64) -> Option<Candidate> {
    let definition = super::corridor_edit::definition(document, corridor)?;
    let rules = crossfall::of_handle(document, corridor.value());
    let over = stretches(document, &definition, &uses(&definition, &rules, gone));
    let seen = super::corridor_site::seen(document, document.get_entity(Handle::new(line))?)?;
    Some(Candidate { handle: line, length: seen.length, start: seen.start, reaches: reaches(&seen, &over) })
}

/// The stretches of the alignments a line was used over, by its `uses`.
fn stretches(document: &Document, definition: &CorridorDefinition, uses: &[(usize, usize, u64, Use)]) -> Vec<(ocs_corridor::Path, f64, f64)> {
    let mut over = Vec::new();
    for &(b, r, ..) in uses {
        let Some(baseline) = definition.baselines.get(b) else { continue };
        let Some(region) = baseline.regions.get(r) else { continue };
        let alignment = super::corridor::civil(document, baseline.alignment, document::classes::aec::civil::CivilKind::Alignment);
        if let Some(path) = alignment.and_then(|a| super::corridor::path(a).ok()) {
            over.push((path, region.start, region.end));
        }
    }
    over
}

/// Whether the line `seen` comes within one of the stretches `over`.
fn reaches(seen: &super::corridor_site::Seen, over: &[(ocs_corridor::Path, f64, f64)]) -> bool {
    over.iter().any(|(path, start, end)| seen.samples.iter().filter_map(|p| path.station_of(*p)).any(|s| s >= start - 1e-6 && s <= end + 1e-6))
}

/// `definition` and `rules` with each line of `swaps` put in the place of
/// the one it is paired with: (gone, new).
pub fn swap(definition: &CorridorDefinition, rules: &[Crossfall], swaps: &[(u64, u64)]) -> (CorridorDefinition, Vec<Crossfall>) {
    let to = |h: u64| swaps.iter().find(|s| s.0 == h).map_or(h, |s| s.1);
    let mut new = definition.clone();
    for target in new.baselines.iter_mut().flat_map(|b| &mut b.regions).flat_map(|r| &mut r.targets) {
        for object in &mut target.objects {
            *object = to(*object);
        }
    }
    let rules = rules.iter().map(|c| Crossfall { lines: c.lines.map(to), ..*c }).collect();
    (new, rules)
}
