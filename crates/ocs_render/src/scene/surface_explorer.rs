//! SURFACEEXPLORER's list (#4772): every surface of the drawing, with the
//! surfaces each composite (`super::composite_surface`) is made of under
//! it, in order, and a difference (volume) surface's base and comparison
//! under it. Each row has the surface's numbers (triangles, plan area,
//! lowest and highest level) and, for a composite, how it stands to its
//! sources. Worked out from the drawing; nothing is written to it.

use std::hash::{Hash, Hasher};

use document::classes::arch::ArchEntityData;
use document::classes::civil::TinOperation;
use document::entities::ExtendedEntityData;
use document::{Document, EntityType, Handle};

use super::composite_surface::{composite_of, Method, Standing};

/// The surface records the list shows.
const SURFACES: [&str; 4] = [
    "AECC_TIN_SURFACE",
    "AECC_GRID_SURFACE",
    "AECC_TIN_VOLUME_SURFACE",
    "AECC_GRID_VOLUME_SURFACE",
];

/// What a surface is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A TIN surface of its own data.
    Tin,
    Grid,
    /// A difference between two surfaces (a TIN or grid volume surface).
    Volume,
    Composite(Method),
}

/// How a row stands under the row above it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// A surface of the drawing, at the top of the list.
    Surface,
    /// The `n`th source (from 0) of the composite above.
    Source(usize),
    /// The base surface of the difference above.
    Base,
    /// The comparison surface of the difference above.
    Comparison,
}

/// A surface's numbers, from its drawn triangles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Facts {
    pub triangles: usize,
    /// In square drawing units.
    pub area: f64,
    pub lowest: f64,
    pub highest: f64,
}

/// One row of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub handle: Handle,
    /// The surface's name; empty for a deleted one.
    pub name: String,
    /// `None` for a source that is no longer in the drawing.
    pub kind: Option<Kind>,
    pub role: Role,
    /// 0 at the top; one more for each composite or difference above.
    pub depth: usize,
    /// The composite or difference this row is under.
    pub parent: Option<Handle>,
    /// Switched off in its composite.
    pub off: bool,
    /// `None` for a surface with no drawn triangle, or a deleted one.
    pub facts: Option<Facts>,
    /// How a composite stands to its sources.
    pub standing: Option<Standing>,
}

fn arch(entity: &EntityType) -> Option<&ArchEntityData> {
    let EntityType::Extended(x) = entity else {
        return None;
    };
    let ExtendedEntityData::Arch(a) = &x.data else {
        return None;
    };
    Some(a)
}

fn surface_record(document: &Document, handle: Handle) -> Option<&ArchEntityData> {
    document
        .get_entity(handle)
        .and_then(arch)
        .filter(|a| SURFACES.contains(&a.dxf_name.as_str()))
}

/// The base and comparison of a difference surface.
fn difference_of(record: &ArchEntityData) -> Option<(Handle, Handle)> {
    let (definitions, _) = record.tin_definitions()?;
    let d = definitions.into_iter().find(|d| {
        matches!(
            d.operation,
            TinOperation::TinVolume { .. } | TinOperation::GridVolume { .. }
        )
    })?;
    Some((
        Handle::new(*d.sources.get(1)?),
        Handle::new(*d.sources.first()?),
    ))
}

/// What the surface `handle` is; `None` when it is no surface.
pub fn kind_of(document: &Document, handle: Handle) -> Option<Kind> {
    let record = surface_record(document, handle)?;
    if let Some(c) = composite_of(document, handle) {
        return Some(Kind::Composite(c.method));
    }
    if record.dxf_name.contains("VOLUME") || difference_of(record).is_some() {
        return Some(Kind::Volume);
    }
    Some(if record.dxf_name == "AECC_GRID_SURFACE" {
        Kind::Grid
    } else {
        Kind::Tin
    })
}

/// The numbers of the surface `handle`, from its drawn triangles.
pub fn facts_of(document: &Document, handle: Handle) -> Option<Facts> {
    let record = surface_record(document, handle)?;
    let tin = ocs_model::entities::civil::current_tin(document, handle)?;
    let (mut triangles, mut area) = (0, 0.0);
    let (mut lowest, mut highest) = (f64::INFINITY, f64::NEG_INFINITY);
    for [a, b, c] in tin.visible_triangles() {
        triangles += 1;
        area += ((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)).abs() / 2.0;
        for p in [a, b, c] {
            lowest = lowest.min(p.z);
            highest = highest.max(p.z);
        }
    }
    (triangles > 0).then_some(Facts {
        triangles,
        area,
        lowest,
        highest,
    })
}

/// The numbers already worked out, by surface and by what its record held:
/// a list of a hundred surfaces works out again only those that changed.
#[derive(Clone, Debug, Default)]
pub struct FactsCache {
    known: std::collections::HashMap<Handle, (u64, Option<Facts>)>,
    /// How many surfaces' numbers were worked out (for tests).
    pub worked_out: usize,
}

impl FactsCache {
    fn get(&mut self, document: &Document, handle: Handle) -> Option<Facts> {
        let record = surface_record(document, handle)?;
        let mut h = rustc_hash::FxHasher::default();
        (&record.raw_dwg_data, &record.raw_dxf_codes).hash(&mut h);
        let state = h.finish();
        if let Some((known, facts)) = self.known.get(&handle) {
            if *known == state {
                return *facts;
            }
        }
        self.worked_out += 1;
        let facts = facts_of(document, handle);
        self.known.insert(handle, (state, facts));
        facts
    }

    /// Forgets the surfaces no longer in `document`.
    fn keep_only(&mut self, document: &Document) {
        self.known.retain(|h, _| surface_record(document, *h).is_some());
    }
}

impl crate::scene::Scene {
    /// The Surface Explorer's rows: every surface by name, each composite's
    /// sources (switched off ones too, deleted ones marked) and each
    /// difference's base and comparison under it, nested composites nested.
    pub fn surface_tree(&self, cache: &mut FactsCache) -> Vec<Row> {
        let document = &self.session.document;
        cache.keep_only(document);
        let mut top: Vec<(String, Handle)> = document
            .entities()
            .filter_map(|e| {
                let h = e.common().handle;
                let name = surface_record(document, h)?.surface_name().unwrap_or_default();
                Some((name, h))
            })
            .collect();
        top.sort_by(|a, b| {
            a.0.to_lowercase()
                .cmp(&b.0.to_lowercase())
                .then(a.1.value().cmp(&b.1.value()))
        });
        let mut rows = Vec::new();
        for (_, h) in top {
            self.push_row(cache, &mut rows, h, Role::Surface, 0, None, false, &mut Vec::new());
        }
        rows
    }

    #[allow(clippy::too_many_arguments)]
    fn push_row(
        &self,
        cache: &mut FactsCache,
        rows: &mut Vec<Row>,
        handle: Handle,
        role: Role,
        depth: usize,
        parent: Option<Handle>,
        off: bool,
        above: &mut Vec<Handle>,
    ) {
        let document = &self.session.document;
        let kind = kind_of(document, handle);
        rows.push(Row {
            handle,
            name: surface_record(document, handle)
                .and_then(|r| r.surface_name())
                .unwrap_or_default(),
            kind,
            role,
            depth,
            parent,
            off,
            facts: kind.and_then(|_| cache.get(document, handle)),
            standing: self.composite_standing(handle),
        });
        // A loop (only in a drawing written elsewhere) is not followed.
        if above.contains(&handle) {
            return;
        }
        above.push(handle);
        match kind {
            Some(Kind::Composite(_)) => {
                let c = composite_of(document, handle).expect("a composite");
                for (k, s) in c.sources.iter().enumerate() {
                    let off = c.off.contains(s);
                    // A source switched off and then deleted is no longer
                    // in the list.
                    if off && document.get_entity(*s).is_none() {
                        continue;
                    }
                    self.push_row(cache, rows, *s, Role::Source(k), depth + 1, Some(handle), off, above);
                }
            }
            Some(Kind::Volume) => {
                if let Some((base, comparison)) =
                    surface_record(document, handle).and_then(difference_of)
                {
                    self.push_row(cache, rows, base, Role::Base, depth + 1, Some(handle), false, above);
                    self.push_row(cache, rows, comparison, Role::Comparison, depth + 1, Some(handle), false, above);
                }
            }
            _ => {}
        }
        above.pop();
    }
}

#[cfg(test)]
#[path = "surface_explorer_tests.rs"]
mod tests;
