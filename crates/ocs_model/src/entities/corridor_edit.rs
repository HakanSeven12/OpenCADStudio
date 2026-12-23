//! What the corridor panels show and change: a corridor's definition, the
//! targets its assemblies take, and its cross sections station by station.

use std::sync::Arc;

use document::classes::arch::ArchEntityData;
use document::classes::civil::{self as c3d, CivilKind, CorridorDefinition, TargetKind};
use document::entities::ExtendedEntityData;
use document::{Document, EntityType, Handle};
use ocs_corridor::Baseline;
use ocs_tin::Vector2;

use super::corridor::{civil, is_built, rebuild};

/// The definition of the corridor `handle`.
pub fn definition(document: &Document, handle: Handle) -> Option<Arc<CorridorDefinition>> {
    super::civil::corridor_read(civil(document, handle.value(), CivilKind::Corridor)?).0
}

/// Why the definition of a corridor is not written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The object is no corridor, or its record is not read.
    Unread,
    /// The record holds the sections another application built, which are
    /// not written again here.
    Built,
    /// The regions follow the alignment's geometry.
    Locked,
    /// What the record's writer says of the new definition.
    Writer(String),
}

/// Whether the definition of the corridor `handle` can be written again.
pub fn editable(document: &Document, handle: Handle) -> Result<(), Refusal> {
    let data = civil(document, handle.value(), CivilKind::Corridor).ok_or(Refusal::Unread)?;
    let definition = definition(document, handle).ok_or(Refusal::Unread)?;
    if is_built(data) || definition.baselines.iter().any(|b| b.built) {
        return Err(Refusal::Built);
    }
    if definition.geometry_lock {
        return Err(Refusal::Locked);
    }
    if definition.baselines.iter().all(|b| b.regions.is_empty()) {
        return Err(Refusal::Unread);
    }
    Ok(())
}

fn arch_mut(document: &mut Document, handle: Handle) -> Option<&mut ArchEntityData> {
    match document.get_entity_mut(handle)? {
        EntityType::Extended(x) => match &mut x.data {
            ExtendedEntityData::Arch(data) => Some(data),
            _ => None,
        },
        _ => None,
    }
}

/// Writes `new` as the definition of the corridor `handle`, which keeps its
/// handle and style. Refused, with the corridor as it was, when its record
/// holds something that would be lost.
pub fn set_definition(document: &mut Document, handle: Handle, new: &CorridorDefinition) -> Result<(), Refusal> {
    editable(document, handle)?;
    let was = document.get_entity(handle).cloned().ok_or(Refusal::Unread)?;
    let old = definition(document, handle).ok_or(Refusal::Unread)?;
    let refused = |e: document::error::DxfError| Refusal::Writer(e.to_string());
    let targets = |d: &CorridorDefinition| d.baselines.iter().flat_map(|b| &b.regions).next().map(|r| r.targets.clone()).unwrap_or_default();
    // Writing what it holds already must give the record back bit for bit.
    c3d::create::set_corridor_region_targets(document, handle, 0, &targets(&old)).map_err(refused)?;
    let style = civil(document, handle.value(), CivilKind::Corridor).and_then(|d| d.typed_handles().get(1).map(|r| r.0));
    let layer = was.common().layer.clone();
    let made = c3d::add_corridor_with_style(document, new, Handle::new(style.unwrap_or(0)), Some(&layer)).map_err(refused)?;
    let data = arch_mut(document, made).map(|d| d.clone());
    document.remove_entity(made);
    let written = data.zip(arch_mut(document, handle)).map(|(data, own)| *own = data);
    // Once more under its own handle.
    let kept = written.ok_or(Refusal::Unread).and_then(|()| c3d::create::set_corridor_region_targets(document, handle, 0, &targets(new)).map_err(refused));
    if kept.is_err() {
        if let Some(own) = document.get_entity_mut(handle) {
            *own = was;
        }
    }
    kept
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
        let kinds = [(width, "TargetHA", TargetKind::Offset), (surface, "TargetDTM", TargetKind::Surface)];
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
pub fn is_line(entity: &EntityType) -> bool {
    super::corridor_site::hash_line(entity, &mut rustc_hash::FxHasher::default()).is_some()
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
    let built = rebuild(document, data).map_err(|e| e.to_string())?;
    let stored = is_built(data) && !built.notes.is_empty();
    let mut cuts = Vec::new();
    if stored {
        for s in data.corridor_sections() {
            let Some(line) = built.baselines.get(s.baseline) else { continue };
            let place = |o: f64, e: f64| line.baseline.world(s.station, o, e).map(|p| [o, p[2]]);
            let mut cut = Cut { baseline: s.baseline, region: s.region, station: s.station, points: vec![], links: vec![] };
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
            for made in &line.regions {
                for s in &made.sections {
                    let place = |o: f64, e: f64| line.baseline.world(s.station, o, e).map(|p| [o, p[2]]);
                    let mut cut = Cut { baseline, region, station: s.station, points: vec![], links: vec![] };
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
