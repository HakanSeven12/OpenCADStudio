//! Writes what a rebuild makes of a corridor into the drawing's records, so
//! that the corridor opens built, here and in the host application.

use document::classes::aec::civil::{
    self as c3d, AppliedSubassembly, CivilKind, CorridorBuild, CorridorDefinition, CorridorLine, CorridorLink, CorridorPoint, CorridorSection, CorridorShape,
};
use document::types::Vector3;
use document::{Document, Handle};

use super::corridor::{civil, rebuild_defined, shown, surface, surfaces, Rebuilt};
use super::corridor_edit::Refusal;

/// The rebuild as the record's writer takes it. `None` when a point of it
/// lies nowhere in the drawing.
fn build(built: &Rebuilt) -> Option<CorridorBuild> {
    let mut out = CorridorBuild::default();
    let (mut low, mut high) = ([f64::MAX; 3], [f64::MIN; 3]);
    let mut region = 0;
    for (baseline, line) in built.baselines.iter().enumerate() {
        for (made, of) in line.regions.iter().zip(&line.baseline.regions) {
            for s in &made.sections {
                let mut subassemblies = Vec::with_capacity(s.subassemblies.len());
                for part in &s.subassemblies {
                    let node = of.assembly.nodes.iter().find(|n| n.key == part.key)?;
                    let (parent, parent_point) = node.parent.map_or((0, 0), |(p, at)| (of.assembly.nodes[p].key, at));
                    for p in &part.shape.points {
                        let at = line.baseline.world(s.station, p.offset, p.elevation)?;
                        for i in 0..3 {
                            (low[i], high[i]) = (low[i].min(at[i]), high[i].max(at[i]));
                        }
                    }
                    let point = |p: &ocs_corridor::Point| CorridorPoint { codes: p.codes.clone(), station: s.station, offset: p.offset, elevation: p.elevation };
                    subassemblies.push(AppliedSubassembly {
                        subassembly: part.key,
                        parent,
                        parent_point,
                        points: part.shape.points.iter().map(point).collect(),
                        links: part.shape.links.iter().map(|l| CorridorLink { codes: l.codes.clone(), points: l.members.clone() }).collect(),
                        shapes: part.shape.areas.iter().map(|a| CorridorShape { codes: a.codes.clone(), links: a.members.clone() }).collect(),
                    });
                }
                out.sections.push(CorridorSection { baseline, region, station: s.station, subassemblies });
            }
            for l in made.feature_lines() {
                let place = |[s, o, e]: &[f64; 3]| line.baseline.world(*s, *o, *e).map(|[x, y, z]| (*s, Vector3::new(x, y, z)));
                out.lines.push(CorridorLine { baseline, code: l.code.clone(), points: l.points.iter().map(place).collect::<Option<_>>()? });
            }
            region += 1;
        }
    }
    let corner = |c: [f64; 3]| Vector3::new(c[0], c[1], c[2]);
    out.extents = [corner(low), corner(high)];
    Some(out)
}

/// Writes the corridor `handle` with the definition `new`, built as a
/// rebuild here makes it. Refused, with the drawing as it was, when the
/// rebuild would leave something out or the record cannot be written.
fn set_built(document: &mut Document, handle: Handle, new: &CorridorDefinition) -> Result<(), Refusal> {
    let rules = super::corridor_crossfall::of_handle(document, handle.value());
    let build = build_of(document, new, &rules)?;
    c3d::set_built_corridor(document, handle, new, &build).map_err(|e| Refusal::Writer(e.to_string()))
}

/// The sections, feature lines and extents a rebuild here gives the
/// definition `new` with the crossfall rules `rules`; refused when it would
/// leave something out.
pub(super) fn build_of(document: &Document, new: &CorridorDefinition, rules: &[super::corridor_crossfall::Crossfall]) -> Result<CorridorBuild, Refusal> {
    let said = |e: ocs_corridor::Error| Refusal::Writer(e.to_string());
    let built = rebuild_defined(document, new, rules).map_err(said)?;
    if built.loses() {
        return Err(Refusal::Lossy);
    }
    build(&built).ok_or(Refusal::Lossy)
}

/// Puts into the records of a drawing about to be saved what its corridors
/// draw since they were rebuilt: their sections, feature lines and
/// surfaces, and the names of the lines they follow. One whose rebuild left
/// something out, or whose record cannot be written, is saved as its record
/// has it. Returns the corridors written.
pub fn write_drawn(document: &mut Document) -> Vec<Handle> {
    let is_drawn = |h: &Handle| civil(document, h.value(), CivilKind::Corridor).is_some_and(|data| shown(document, data).is_some());
    let corridors: Vec<Handle> = document.entities().map(|e| e.common().handle).filter(is_drawn).collect();
    let mut written = Vec::new();
    for h in corridors {
        let Some(data) = civil(document, h.value(), CivilKind::Corridor) else { continue };
        let Some(definition) = super::civil::corridor_read(data).0 else { continue };
        // Found by the corridor's record as it is: before it is written.
        let made: Vec<_> = surfaces(data).into_iter().filter_map(|s| Some((s, surface(document, s)?.1))).collect();
        if set_built(document, h, &definition).is_err() {
            continue;
        }
        for (surface, tin) in made {
            // One that cannot be written keeps the triangles it had.
            let _kept = c3d::set_tin_surface_stored_triangles(document, surface, &tin);
        }
        // The names of the lines it follows go with it, also for targets
        // set elsewhere, so one replaced later is offered by its name. Rules
        // kept in a version not known stay as they are.
        let rules = super::corridor_crossfall::of_handle(document, h.value());
        let _kept = super::corridor_crossfall::set(document, h, &rules);
        written.push(h);
    }
    written
}
