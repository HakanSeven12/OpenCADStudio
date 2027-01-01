//! What the corridor panels show and change: a corridor's definition, the
//! targets its assemblies take, and its cross sections station by station.

use std::sync::Arc;

use document::classes::aec::civil::{self as c3d, CivilKind, CorridorBuild, CorridorDefinition, TargetKind};
use document::{Document, EntityType, Handle};
use ocs_corridor::Baseline;
use ocs_tin::Vector2;

use super::corridor::{civil, is_built, rebuild_at};
use super::corridor_crossfall::{self as crossfall, Crossfall};
/// Why two strings give a strip no slope at a section.
pub use ocs_corridor::NoSlope;

/// The definition of the corridor `handle`.
pub fn definition(document: &Document, handle: Handle) -> Option<Arc<CorridorDefinition>> {
    super::civil::corridor_read(civil(document, handle.value(), CivilKind::Corridor)?).0
}

/// Why the definition of a corridor is not written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The object is no corridor, or its record is not read.
    Unread,
    /// The corridor is built, and a rebuild here would leave out some of
    /// what its sections follow.
    Lossy,
    /// What the record's writer says of the new definition.
    Writer(String),
    /// New crossfall rules where the corridor keeps its rules in a version
    /// this program does not know.
    RulesNotKnown,
}

/// Whether the definition of the corridor `handle` can be written again.
pub fn editable(document: &Document, handle: Handle) -> Result<(), Refusal> {
    let data = civil(document, handle.value(), CivilKind::Corridor).ok_or(Refusal::Unread)?;
    let definition = definition(document, handle).ok_or(Refusal::Unread)?;
    if is_built(data) && rebuild_at(document, handle).is_ok_and(|b| b.loses()) {
        return Err(Refusal::Lossy);
    }
    if definition.baselines.iter().all(|b| b.regions.is_empty()) {
        return Err(Refusal::Unread);
    }
    Ok(())
}

/// A new definition of a corridor that is known to be writable.
pub struct Change {
    corridor: Handle,
    definition: CorridorDefinition,
    /// The crossfall rules that go with `definition`.
    rules: Vec<Crossfall>,
    /// The sections `definition` gives, for a corridor that is built.
    build: Option<CorridorBuild>,
}

impl Change {
    /// Writes the change into the drawing it was made for. The corridor keeps
    /// its handle, its styles and whatever else its record holds.
    pub fn write(&self, document: &mut Document) -> Result<(), Refusal> {
        let done = match &self.build {
            Some(build) => c3d::set_built_corridor(document, self.corridor, &self.definition, build),
            None => c3d::set_corridor_definition(document, self.corridor, &self.definition),
        };
        done.map_err(|e| Refusal::Writer(e.to_string()))?;
        // Rules in a version not known stay as they are.
        if crossfall::of_handle(document, self.corridor.value()) != self.rules {
            let _kept = crossfall::set(document, self.corridor, &self.rules);
        }
        Ok(())
    }
}

/// `new` as a change of the corridor `handle`, tried on a copy: the drawing
/// is not touched. A corridor that is built is written with the sections
/// `new` gives. Refused when some of them would be lost or the record cannot
/// be written.
/// The crossfall rules go with it: `rules` as given, or those the corridor
/// has, following its regions (see [`crossfall::follow`]). New rules are
/// refused where the corridor keeps its rules in a version not known.
pub fn change(document: &Document, handle: Handle, new: &CorridorDefinition, rules: Option<&[Crossfall]>) -> Result<Change, Refusal> {
    editable(document, handle)?;
    let built = civil(document, handle.value(), CivilKind::Corridor).is_some_and(is_built);
    let old = definition(document, handle).ok_or(Refusal::Unread)?;
    let rules = match rules {
        // Rules kept in a version not known are not read, so new ones cannot
        // be written beside them; without new ones they stay as they are.
        Some(given) if !given.is_empty() && crossfall_unknown(document, handle) => return Err(Refusal::RulesNotKnown),
        Some(given) => given.to_vec(),
        None => crossfall::follow(&old, new, &crossfall::of_handle(document, handle.value())),
    };
    let build = built.then(|| super::corridor_write::build_of(document, new, &rules)).transpose()?;
    let change = Change { corridor: handle, definition: new.clone(), rules, build };
    change.write(&mut document.clone())?;
    Ok(change)
}

/// Whether the corridor `handle` keeps crossfall rules in a version this
/// program does not know.
fn crossfall_unknown(document: &Document, handle: Handle) -> bool {
    document.get_entity(handle).is_some_and(|e| crossfall::read(&e.common().extended_data).is_err())
}

/// The slope the strings `lines` give the strip `subassembly` at the first
/// section of region `region` of baseline `baseline`, built as `new` has it:
/// outwards from its inner edge, falling negative, as the assembly gives a
/// lane's slope. `None` where that cannot be told: the region or the part is
/// not there, or the part is no strip.
pub fn crossfall_at_start(document: &Document, new: &CorridorDefinition, baseline: usize, region: usize, subassembly: u64, lines: [u64; 2]) -> Option<Result<f64, ocs_corridor::NoSlope>> {
    let rule = Crossfall { baseline, region, subassembly, lines };
    let built = super::corridor::rebuild_defined(document, new, &[rule]).ok()?;
    let line = built.baselines.get(baseline)?;
    let (made, of) = (line.regions.get(region)?, line.baseline.regions.get(region)?);
    let node = of.assembly.nodes.iter().find(|n| n.key == subassembly)?;
    let (_, pairs) = ocs_corridor::fit::strip_edges(&node.shape)?;
    let &(outer, inner) = pairs.first()?;
    let first = made.sections.first()?;
    let part = first.subassemblies.iter().find(|p| p.key == subassembly)?;
    let (o, i) = (part.shape.points.get(outer)?, part.shape.points.get(inner)?);
    let side = if o.offset < i.offset { -1.0 } else { 1.0 };
    let mut ground = super::corridor_site::Ground::new(document);
    for l in lines {
        ground.level_line(l);
    }
    let at = line.baseline.path.at(first.station)?;
    let between = ocs_corridor::Between { lines };
    Some(between.slope(&ground, &at, i.offset).map(|s| s * side))
}

/// The alignment's stations a baseline runs over: its start and end.
pub fn range(document: &Document, alignment: u64) -> Option<(f64, f64)> {
    let path = super::corridor::path(civil(document, alignment, CivilKind::Alignment)?).ok()?;
    Some((path.start(), path.end()))
}

/// A target one subassembly of an assembly takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetSlot {
    pub subassembly: u64,
    /// The subassembly's name, or its place in the assembly.
    pub part: String,
    /// The parameter's name in the record.
    pub name: String,
    pub kind: TargetKind,
}

/// The targets of `assembly` that a rebuild here follows, with the names
/// stock subassemblies give them.
pub fn target_slots(document: &Document, assembly: u64) -> Vec<TargetSlot> {
    let layout = civil(document, assembly, CivilKind::Assembly).and_then(|a| a.assembly_layout());
    let mut out = Vec::new();
    let parts = layout.into_iter().flat_map(|l| l.attachments).map(|a| a.subassembly);
    for (i, h) in parts.enumerate() {
        let Some(part) = civil(document, h, CivilKind::Subassembly) else { continue };
        let named = super::corridor::stored_name(part);
        let (width, surface) = super::corridor::takes(part);
        let kinds = [(width, "TargetHA", TargetKind::Offset), (width, "TargetVA", TargetKind::Elevation), (surface, "TargetDTM", TargetKind::Surface)];
        out.extend(kinds.into_iter().filter(|k| k.0).map(|(_, name, kind)| TargetSlot {
            subassembly: h,
            part: named.clone().unwrap_or_else(|| format!("{}", i + 1)),
            name: name.into(),
            kind,
        }));
    }
    out
}

/// Whether `entity` is a line a width target can follow.
pub fn is_line(document: &Document, entity: &EntityType) -> bool {
    super::corridor_site::is_line(document, entity)
}

/// Whether `entity` is a line an elevation target can follow.
pub fn has_levels(document: &Document, entity: &EntityType) -> bool {
    super::corridor_site::has_levels(document, entity)
}

/// A point of a cross section: its offset, its elevation and its codes.
pub type CutPoint = ([f64; 2], Vec<String>);

/// A cross section of a corridor.
#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    pub baseline: usize,
    /// Counted across the baselines.
    pub region: usize,
    pub station: f64,
    pub points: Vec<CutPoint>,
    /// Each link's codes and its places (offset, elevation).
    pub links: Vec<(Vec<String>, Vec<[f64; 2]>)>,
    /// Where the strings a strip takes its crossfall from cross it.
    pub strings: Vec<StringMark>,
}

/// Where the two strings of a strip's crossfall cross a section (offset,
/// elevation; `None` for one that does not), and the slope they give it:
/// outwards from the strip's inner edge, falling negative.
#[derive(Debug, Clone, PartialEq)]
pub struct StringMark {
    pub subassembly: u64,
    pub crossings: [Option<[f64; 2]>; 2],
    pub slope: Option<f64>,
}

/// The marks of the rules of region `r` of a baseline at the section `s`.
fn marks(rules: &[Crossfall], b: usize, r: usize, region: &ocs_corridor::Region, path: &ocs_corridor::Path, s: &ocs_corridor::Section, site: &super::corridor_site::Ground) -> Vec<StringMark> {
    use ocs_corridor::Site;
    let mut out = Vec::new();
    let Some(at) = path.at(s.station) else { return out };
    for rule in rules.iter().filter(|c| c.baseline == b && c.region == r) {
        let Some(node) = region.assembly.nodes.iter().find(|n| n.key == rule.subassembly) else { continue };
        let Some((_, pairs)) = ocs_corridor::fit::strip_edges(&node.shape) else { continue };
        let Some(&(outer, inner)) = pairs.first() else { continue };
        let Some(part) = s.subassemblies.iter().find(|p| p.key == rule.subassembly) else { continue };
        let (Some(o), Some(i)) = (part.shape.points.get(outer), part.shape.points.get(inner)) else { continue };
        let side = if o.offset < i.offset { -1.0 } else { 1.0 };
        let nearest = |line: u64| site.levels(line, &at).into_iter().min_by(|a, b| (a[0] - i.offset).abs().total_cmp(&(b[0] - i.offset).abs()));
        let slope = ocs_corridor::Between { lines: rule.lines }.slope(site, &at, i.offset).ok().map(|v| v * side);
        out.push(StringMark { subassembly: rule.subassembly, crossings: rule.lines.map(nearest), slope });
    }
    out
}

/// The cross sections of a corridor in the order of its regions.
#[derive(Debug, Clone, PartialEq)]
pub struct Cuts {
    baselines: Vec<Baseline>,
    pub cuts: Vec<Cut>,
    /// They are the sections the drawing holds, not a rebuild's.
    pub stored: bool,
}

/// The cross sections of the corridor `handle` as it draws them.
pub fn cuts(document: &Document, handle: Handle) -> Result<Cuts, String> {
    let data = civil(document, handle.value(), CivilKind::Corridor).ok_or("the object is not a corridor")?;
    let built = rebuild_at(document, handle).map_err(|e| e.to_string())?;
    let stored = is_built(data) && built.loses();
    let rules = crossfall::of_handle(document, handle.value());
    let mut site = super::corridor_site::Ground::new(document);
    for l in rules.iter().flat_map(|c| c.lines) {
        site.level_line(l);
    }
    let mut cuts = Vec::new();
    if stored {
        for s in data.corridor_sections() {
            let Some(line) = built.baselines.get(s.baseline) else { continue };
            let place = |o: f64, e: f64| line.baseline.world(s.station, o, e).map(|p| [o, p[2]]);
            let mut cut = Cut { baseline: s.baseline, region: s.region, station: s.station, points: vec![], links: vec![], strings: vec![] };
            for part in &s.subassemblies {
                let at = |i: &usize| part.points.get(*i).and_then(|p| place(p.offset, p.elevation));
                cut.points.extend(part.points.iter().filter_map(|p| Some((place(p.offset, p.elevation)?, p.codes.clone()))));
                cut.links.extend(part.links.iter().map(|l| (l.codes.clone(), l.points.iter().filter_map(at).collect())));
            }
            cuts.push(cut);
        }
    } else {
        let mut region = 0;
        for (baseline, line) in built.baselines.iter().enumerate() {
            for (r, (made, of)) in line.regions.iter().zip(&line.baseline.regions).enumerate() {
                for s in &made.sections {
                    let place = |o: f64, e: f64| line.baseline.world(s.station, o, e).map(|p| [o, p[2]]);
                    let strings = marks(&rules, baseline, r, of, &line.baseline.path, s, &site);
                    let mut cut = Cut { baseline, region, station: s.station, points: vec![], links: vec![], strings };
                    for shape in s.subassemblies.iter().map(|m| &m.shape) {
                        let at = |i: &usize| shape.points.get(*i).and_then(|p| place(p.offset, p.elevation));
                        cut.points.extend(shape.points.iter().filter_map(|p| Some((place(p.offset, p.elevation)?, p.codes.clone()))));
                        cut.links.extend(shape.links.iter().map(|l| (l.codes.clone(), l.members.iter().filter_map(at).collect())));
                    }
                    cuts.push(cut);
                }
                region += 1;
            }
        }
    }
    Ok(Cuts { baselines: built.baselines.into_iter().map(|b| b.baseline).collect(), cuts, stored })
}

impl Cuts {
    /// The surface `handle` along the section `cut`, `reach` to each side:
    /// pieces of (offset, elevation).
    pub fn ground(&self, document: &Document, handle: Handle, cut: &Cut, reach: f64) -> Vec<Vec<[f64; 2]>> {
        let end = |o: f64| self.baselines.get(cut.baseline)?.world(cut.station, o, 0.0).map(|[x, y, _]| Vector2::new(x, y));
        let found = || super::civil::surface_cutter(document, handle)?.cut(&[end(-reach)?, end(reach)?]).ok();
        let pieces = found().unwrap_or_default();
        pieces.iter().map(|piece| piece.iter().map(|p| [p.chainage - reach, p.position.z]).collect()).collect()
    }
}

#[cfg(test)]
mod tests {
    /// Measured: the marker, an empty text, the name when there is one, and
    /// a list of files or a JSON text.
    #[test]
    fn a_civil_object_s_name_is_not_its_marker_or_its_files() {
        let named = |texts: &[&str]| texts.iter().find(|t| super::super::corridor::is_name(t)).map(|t| t.to_string());
        assert_eq!(named(&["AeccImpAssembly", "", "Road", ""]).as_deref(), Some("Road"));
        assert_eq!(named(&["AeccImpSubassembly", "", "", "[ \"Stock.dll\" ]"]), None);
        assert_eq!(named(&["AeccImpSubassembly", "", "", "{\"id\": 1}"]), None);
    }
}
