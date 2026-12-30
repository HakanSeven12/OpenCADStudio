//! Choosing IFC objects by clicking their lines in the drawing.

use std::collections::{BTreeSet, HashMap};

use document::{EntityType, Handle};
use glam::{DMat4, DVec3};

use super::{NAME, PICKED};
use crate::command::{CadCommand, CmdResult};

/// The lines a reference draws, each with the objects it is of.
#[derive(Clone, Debug, Default)]
pub struct Lines {
    /// From the drawing into the block.
    into: DMat4,
    lines: Vec<([DVec3; 2], Vec<u32>)>,
}

impl Lines {
    /// Of the block's entities, placed in the drawing by `to_drawing`.
    pub fn of<'a>(entities: impl Iterator<Item = &'a EntityType>, to_drawing: DMat4) -> Lines {
        let one = |e: &EntityType| {
            let EntityType::Line(line) = e else { return None };
            let source = ocs_io::ifc_plan::source::read(&line.common)?;
            let ends = [&line.start, &line.end].map(|p| DVec3::new(p.x, p.y, p.z));
            Some((ends, source.elements.iter().map(|e| e.step_id).collect()))
        };
        Lines { into: to_drawing.inverse(), lines: entities.filter_map(one).collect() }
    }

    /// The object whose line is nearest to a place in the drawing. Where a line
    /// is of several, one that is not in `but` comes first.
    pub fn at(&self, p: DVec3, but: &BTreeSet<u32>) -> Option<u32> {
        let p = self.into.transform_point3(p);
        let far = |[a, b]: [DVec3; 2]| {
            let along = b - a;
            let t = ((p - a).dot(along) / along.length_squared().max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
            p.distance_squared(a + along * t)
        };
        let (_, of) = self.lines.iter().min_by(|a, b| far(a.0).total_cmp(&far(b.0)))?;
        of.iter().find(|k| !but.contains(k)).or(of.first()).copied()
    }
}

/// Asks for one object after another. Each is said by its name; one that is
/// clicked again is left out.
pub struct ObjectsPick {
    files: HashMap<Handle, Lines>,
    /// What an object is called.
    names: HashMap<(Handle, u32), String>,
    chosen: HashMap<Handle, BTreeSet<u32>>,
}

impl ObjectsPick {
    pub fn new(files: HashMap<Handle, Lines>, names: HashMap<(Handle, u32), String>, chosen: HashMap<Handle, BTreeSet<u32>>) -> Self {
        Self { files, names, chosen }
    }

    fn count(&self) -> i64 {
        self.chosen.values().map(|c| c.len() as i64).sum()
    }
}

impl CadCommand for ObjectsPick {
    fn name(&self) -> &'static str {
        NAME
    }

    fn prompt(&self) -> String {
        crate::tr!("cloud-compare", "pick-objects", count = self.count())
    }

    fn needs_entity_pick(&self) -> bool {
        true
    }

    fn on_entity_pick(&mut self, handle: Handle, point: DVec3) -> CmdResult {
        let of = self.chosen.entry(handle).or_default();
        let Some(object) = self.files.get(&handle).and_then(|lines| lines.at(point, of)) else {
            return CmdResult::ReportError(crate::tr!("cloud-compare", "no-object-there"));
        };
        let name = self.names.get(&(handle, object)).cloned().unwrap_or_else(|| format!("#{object}"));
        if of.remove(&object) {
            CmdResult::ReportMessage(crate::tr!("cloud-compare", "object-out", name = name))
        } else {
            of.insert(object);
            CmdResult::ReportMessage(crate::tr!("cloud-compare", "object-in", name = name))
        }
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    /// Hands what is chosen back: `objects`, and for each reference its handle
    /// with the numbers of its objects.
    fn on_enter(&mut self) -> CmdResult {
        let of = |(insert, objects): (&Handle, &BTreeSet<u32>)| format!(" {:X}:{}", insert.value(), objects.iter().map(u32::to_string).collect::<Vec<_>>().join(","));
        CmdResult::Dispatch(format!("{PICKED} objects{}", self.chosen.iter().map(of).collect::<String>()))
    }
}
