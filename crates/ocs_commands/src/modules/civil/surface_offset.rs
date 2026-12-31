//! SURFACEOFFSET's command line, for scripts, and the picks its panel
//! steps aside for; bare, the command opens the panel.
//!
//! `SURFACEOFFSET SURFACE "<surface>" OFFSET <distance> [OFFSET ...]
//! [BOUNDARY <handle> ...] [EXCEPT <handle> ...] [NAME "<name>"]
//! [LAYER "<layer>"] [PARTS SEPARATE|ONE]`. A negative offset lowers. Each
//! boundary at each offset is a surface of its own, or with PARTS ONE all
//! boundaries at an offset are the parts of one surface; the EXCEPT outlines
//! are left out of all. Without a boundary it is the whole surface.

use super::conform::{number, words};
use crate::command::{CadCommand, CmdResult, InputKind, SelectionEntity};
use document::{EntityType, Handle};
use glam::DVec3;

pub const NAME: &str = "SURFACEOFFSET";

/// What a SURFACEOFFSET asks for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    pub surface: String,
    pub offsets: Vec<f64>,
    /// None: the whole surface.
    pub boundaries: Vec<Handle>,
    /// Closed outlines whose inside is left out.
    pub except: Vec<Handle>,
    pub name: Option<String>,
    pub layer: Option<String>,
    /// All boundaries as the parts of one surface.
    pub one: bool,
}

/// The distances of a comma separated list.
pub fn offsets(text: &str) -> Result<Vec<f64>, String> {
    text.split(',').map(str::trim).filter(|t| !t.is_empty()).map(|t| number("OFFSET", t)).collect()
}

/// Reads a SURFACEOFFSET line (its first word the command).
pub fn parse(command_text: &str) -> Result<Request, String> {
    let mut request = Request::default();
    let mut rest = words(command_text)?.into_iter().skip(1);
    while let Some(keyword) = rest.next() {
        let key = keyword.to_ascii_uppercase();
        let Some(value) = rest.next() else {
            return Err(format!("{key} needs a value."));
        };
        let handle = || u64::from_str_radix(value.trim(), 16).map(Handle::new).map_err(|_| format!("{key} is an object's handle, not \"{value}\"."));
        match key.as_str() {
            "SURFACE" => request.surface = value,
            "OFFSET" => request.offsets.extend(offsets(&value)?),
            "BOUNDARY" => request.boundaries.push(handle()?),
            "EXCEPT" => request.except.push(handle()?),
            "NAME" => request.name = Some(value),
            "LAYER" => request.layer = Some(value),
            "PARTS" => {
                request.one = match value.to_ascii_uppercase().as_str() {
                    "ONE" => true,
                    "SEPARATE" => false,
                    _ => return Err(format!("PARTS is SEPARATE or ONE, not \"{value}\".")),
                }
            }
            _ => return Err(format!("Unknown option \"{keyword}\": SURFACE, OFFSET, BOUNDARY, EXCEPT, NAME, LAYER or PARTS.")),
        }
    }
    for (missing, key) in [(request.surface.is_empty(), "SURFACE"), (request.offsets.is_empty(), "OFFSET")] {
        if missing {
            return Err(format!("{key} is missing."));
        }
    }
    Ok(request)
}

/// Chords per radian of a boundary's arcs: 0.3 mm off a 100 m radius.
const CHORDS_PER_RADIAN: f64 = 200.0;

/// The closed plan outline of object `h`, without its closing point.
pub fn outline(doc: &document::Document, h: Handle) -> Result<Vec<ocs_tin::Vector3>, String> {
    let none = || crate::tf!("object {} is not a closed outline", format!("{:X}", h.value())).into_owned();
    let entity = doc.get_entity(h).ok_or_else(none)?;
    let mut path: Vec<[f64; 2]> = match entity {
        EntityType::LwPolyline(_) | EntityType::Polyline2D(_) | EntityType::Circle(_) => {
            let curve = crate::entities::curve::entity_curve(entity).ok_or_else(none)?;
            curve.tessellate(CHORDS_PER_RADIAN).into_iter().map(|[x, y, _]| [x, y]).collect()
        }
        entity => super::quick_profile::object_path(doc, entity).ok_or_else(none)?,
    };
    let (Some(first), Some(last)) = (path.first(), path.last()) else {
        return Err(none());
    };
    if path.len() < 4 || (first[0] - last[0]).hypot(first[1] - last[1]) > 1e-6 {
        return Err(none());
    }
    path.pop();
    Ok(path.into_iter().map(|[x, y]| ocs_tin::Vector3::new(x, y, 0.0)).collect())
}

/// All of surface `source`, less what is inside `except`.
fn whole(doc: &document::Document, source: Handle, triangles: &[[ocs_tin::Vector3; 3]], unit: f64, except: &[Vec<ocs_tin::Vector3>]) -> Result<ocs_tin::Clip, String> {
    if except.is_empty() {
        let tin = crate::entities::civil::engine_tin(doc, source).ok_or("the source is not a surface")?;
        let area = triangles.iter().map(|[a, b, c]| ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() / 2.0).sum();
        return Ok(ocs_tin::Clip { tin, area, wanted: area });
    }
    let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in triangles.iter().flatten() {
        (low, high) = ([low[0].min(p.x), low[1].min(p.y)], [high[0].max(p.x), high[1].max(p.y)]);
    }
    let corner = |x: f64, y: f64| ocs_tin::Vector3::new(x, y, 0.0);
    let (x0, y0, x1, y1) = (low[0] - 1.0, low[1] - 1.0, high[0] + 1.0, high[1] + 1.0);
    let around = vec![corner(x0, y0), corner(x1, y0), corner(x1, y1), corner(x0, y1)];
    let clip = ocs_tin::clip_surface(triangles, unit, &[around], except).map_err(|e| e.0.to_string())?;
    // The box is wider than the surface by design.
    Ok(ocs_tin::Clip { wanted: clip.area, ..clip })
}

/// A part of a surface, with the handle of its boundary.
pub type Part = (String, ocs_tin::Clip);

/// The parts of surface `source` inside the boundaries of `request`, each
/// with its boundary's handle (all handles for one surface of several
/// parts), and the boundaries that cannot be cut, with the reason. Without a
/// boundary it is the whole surface, its triangles untouched.
pub fn cut(doc: &document::Document, source: Handle, request: &Request) -> Result<(Vec<Part>, Vec<String>), String> {
    let triangles = crate::entities::civil::engine_source(doc, source)?;
    let unit = crate::entities::civil::metres_per_unit(doc);
    let except = request.except.iter().map(|h| outline(doc, *h)).collect::<Result<Vec<_>, _>>()?;
    if request.boundaries.is_empty() {
        return Ok((vec![(String::new(), whole(doc, source, &triangles, unit, &except)?)], Vec::new()));
    }
    let (mut clips, mut refused, mut outlines) = (Vec::new(), Vec::new(), Vec::new());
    for h in &request.boundaries {
        match outline(doc, *h) {
            Ok(o) => outlines.push((format!("{:X}", h.value()), vec![o])),
            Err(e) => refused.push(e),
        }
    }
    if request.one && !outlines.is_empty() {
        let (names, parts): (Vec<_>, Vec<_>) = outlines.into_iter().unzip();
        outlines = vec![(names.join(" "), parts.into_iter().flatten().collect())];
    }
    for (name, parts) in outlines {
        match ocs_tin::clip_surface(&triangles, unit, &parts, &except) {
            Ok(clip) => clips.push((name, clip)),
            Err(e) => refused.push(format!("{name} ({})", e.0)),
        }
    }
    Ok((clips, refused))
}

/// Hands a pick back to the panel: `<SURFACE|BOUNDARY|EXCEPT> <handles>`;
/// alone, the panel comes back unchanged.
pub const PICKED: &str = "_SURFACEOFFSET_PICKED";

/// What the panel asks to have picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Surface,
    Boundaries,
    Except,
}

/// Whether an object can be a boundary: a closed polyline or a circle.
pub fn is_outline(entity: &EntityType) -> bool {
    match entity {
        EntityType::LwPolyline(p) => p.is_closed,
        EntityType::Polyline2D(p) => p.is_closed(),
        EntityType::Polyline3D(p) => p.is_closed(),
        entity => matches!(entity, EntityType::Circle(_)),
    }
}

/// Whether an object is a TIN or grid surface.
pub fn is_surface(entity: &EntityType) -> bool {
    matches!(crate::modules::surface::command::civil_class(entity), Some("AECC_TIN_SURFACE" | "AECC_GRID_SURFACE"))
}

/// The selection the panel steps aside for, ended by Enter.
pub struct OffsetPickCommand {
    pick: Pick,
    picked: Vec<Handle>,
}

impl OffsetPickCommand {
    pub fn new(pick: Pick) -> Self {
        OffsetPickCommand { pick, picked: Vec::new() }
    }
}

impl CadCommand for OffsetPickCommand {
    fn name(&self) -> &'static str {
        NAME
    }

    fn prompt(&self) -> String {
        match self.pick {
            Pick::Surface => crate::t!("Select the surface to offset, then press Enter:"),
            Pick::Boundaries => crate::t!("Select the closed boundaries, then press Enter:"),
            Pick::Except => crate::t!("Select the closed areas to leave out, then press Enter:"),
        }
        .into_owned()
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        let key = match self.pick {
            Pick::Surface => "SURFACE",
            Pick::Boundaries => "BOUNDARY",
            Pick::Except => "EXCEPT",
        };
        let handles: String = self.picked.iter().map(|h| format!(" {:X}", h.value())).collect();
        CmdResult::Dispatch(format!("{PICKED} {key}{handles}"))
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Dispatch(PICKED.into())
    }

    fn selection_entities(&self) -> Option<&dyn crate::command::SelectionEntities> {
        Some(self)
    }

    fn selection_entities_mut(&mut self) -> Option<&mut dyn crate::command::SelectionEntities> {
        Some(self)
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for OffsetPickCommand {
    fn is_selection_gathering(&self) -> bool {
        true
    }
    fn on_selection_complete(&mut self, _handles: Vec<Handle>) -> CmdResult {
        // The set grows until Enter.
        CmdResult::NeedPoint
    }
}

impl crate::command::SelectionEntities for OffsetPickCommand {
    fn needs_selection_entities(&self) -> bool {
        true
    }
    fn inject_selection_entities(&mut self, entities: Vec<SelectionEntity>) {
        let keeps = if self.pick == Pick::Surface { is_surface } else { is_outline };
        self.picked = entities.iter().filter(|e| keeps(&e.entity)).map(|e| e.handle).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_read() {
        let r = parse(r#"SURFACEOFFSET SURFACE "Design top" OFFSET -0.04,-0.1 OFFSET -0.73 BOUNDARY 3E39E boundary 3e3a0 EXCEPT 3E3B4 NAME "1A" LAYER "SG" PARTS one"#).unwrap();
        assert!(r.one);
        assert_eq!(r.surface, "Design top");
        assert_eq!(r.offsets, [-0.04, -0.1, -0.73]);
        assert_eq!(r.boundaries, [Handle::new(0x3E39E), Handle::new(0x3E3A0)]);
        assert_eq!(r.except, [Handle::new(0x3E3B4)]);
        assert_eq!((r.name.as_deref(), r.layer.as_deref()), (Some("1A"), Some("SG")));
    }

    #[test]
    fn bad_lines_are_refused() {
        for (line, why) in [
            ("SURFACEOFFSET OFFSET -1 BOUNDARY 1", "SURFACE is missing"),
            ("SURFACEOFFSET SURFACE A BOUNDARY 1", "OFFSET is missing"),
            ("SURFACEOFFSET SURFACE A OFFSET deep BOUNDARY 1", "OFFSET"),
            ("SURFACEOFFSET SURFACE A OFFSET -1 BOUNDARY road", "handle"),
            ("SURFACEOFFSET SURFACE A DEPTH 1", "Unknown option"),
            ("SURFACEOFFSET SURFACE A PARTS many", "PARTS is"),
            ("SURFACEOFFSET SURFACE", "needs a value"),
        ] {
            assert!(parse(line).unwrap_err().contains(why), "{line}");
        }
    }
}
