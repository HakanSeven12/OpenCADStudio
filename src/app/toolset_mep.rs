//! The commands of the MEP tab carried out.

use document::classes::aec::arch::ArchPlace;
use document::classes::aec::mep::{add_mep_objects, MepObject, NewMepObject, RunKind, RunSection};
use document::types::Vector3;
use document::{EntityType, Handle};
use glam::DVec3;

use crate::app::building::{few_points, place, stored};
use crate::app::OpenCADStudio;
use crate::entities::arch;
use crate::modules::surface::command::SurfaceRequest;
use crate::scene::ChangeKind;

/// How far a wire bends between two points, in radians.
const BEND: f64 = 1.0;
/// The pieces a flexible run has between two points.
const PIECES: usize = 6;

pub(super) fn size(req: &SurfaceRequest, key: &str) -> Result<f64, String> {
    let value = req.value(key, 0.0);
    if value > 0.0 { Ok(value) } else { Err(crate::t!("One of the values is out of range.").into_owned()) }
}

fn new(object: MepObject, place: ArchPlace) -> NewMepObject {
    NewMepObject { object, place, before: None, after: None, identifier: ocs_session::block_authoring::new_guid() }
}

/// The place at `origin` whose X axis runs along `way`, its upper side up.
pub(super) fn along(origin: DVec3, way: DVec3) -> ArchPlace {
    let up = if way.z.abs() > 1.0 - 1e-9 { DVec3::X } else { DVec3::Z };
    place(origin, way, (up - way * up.dot(way)).normalize())
}

/// The points of a path without repeated ones.
pub(super) fn path_of(points: &[DVec3], lift: f64) -> Result<Vec<DVec3>, String> {
    let mut path: Vec<DVec3> = points.iter().map(|p| *p + DVec3::Z * lift).collect();
    path.dedup_by(|a, b| a.distance(*b) < 1e-9);
    if path.len() < 2 { Err(few_points()) } else { Ok(path) }
}

/// A smooth way through `path`.
fn smooth(path: &[DVec3]) -> Vec<DVec3> {
    let at = |k: isize| path[k.clamp(0, path.len() as isize - 1) as usize];
    let mut way = vec![path[0]];
    for k in 0..path.len() as isize - 1 {
        let (a, b, c, d) = (at(k - 1), at(k), at(k + 1), at(k + 2));
        way.extend((1..=PIECES).map(|step| {
            let t = step as f64 / PIECES as f64;
            let (near, far) = ((c - a) / 2.0, (d - b) / 2.0);
            b + near * t + (3.0 * (c - b) - 2.0 * near - far) * t * t + (2.0 * (b - c) + near + far) * t * t * t
        }));
    }
    way
}

/// Straight runs from point to point that meet along their mitres.
fn runs(path: &[DVec3], kind: RunKind, section: RunSection) -> Vec<NewMepObject> {
    let ways: Vec<DVec3> = path.windows(2).map(|ends| (ends[1] - ends[0]).normalize()).collect();
    let mut made = Vec::with_capacity(ways.len());
    for (k, way) in ways.iter().enumerate() {
        let place = along(path[k], *way);
        let mitre = |other: Option<&DVec3>, sign: f64| {
            let normal = other.map_or(DVec3::ZERO, |other| (*way + *other).normalize_or_zero()) * sign;
            let own = |axis: Vector3| normal.dot(DVec3::new(axis.x, axis.y, axis.z));
            Vector3::new(own(place.x_axis), own(place.y_axis), own(place.z_axis))
        };
        let (before, after) = (k.checked_sub(1), (k + 1 < ways.len()).then_some(k + 1));
        let object = MepObject::Run {
            kind,
            section,
            length: path[k].distance(path[k + 1]),
            start_cut: mitre(before.map(|k| &ways[k]), -1.0),
            end_cut: mitre(after.map(|k| &ways[k]), 1.0),
        };
        made.push(NewMepObject { before, after, ..new(object, place) });
    }
    made
}

/// A wire from `from` to `to`, bent to the right of its way.
fn wire(from: DVec3, to: DVec3) -> Option<NewMepObject> {
    let chord = (to - from).truncate();
    let radius = chord.length() / (2.0 * (BEND / 2.0).sin());
    let left = chord.try_normalize()?.perp();
    let middle = (from + to) / 2.0;
    let center = middle + (left * radius * (BEND / 2.0).cos()).extend(0.0);
    let start = (from - center).truncate().try_normalize()?.extend(0.0);
    Some(new(MepObject::Wire { radius, sweep: BEND }, place(center, start, DVec3::Z)))
}

impl OpenCADStudio {
    /// The block of the first reference picked.
    pub(super) fn picked_block(&self, i: usize, req: &SurfaceRequest) -> Result<Handle, String> {
        let document = &self.tabs[i].scene.session.document;
        let block = req.objects[0].iter().find_map(|handle| match document.get_entity(*handle)? {
            EntityType::Insert(insert) => Some(document.block_records.get(&insert.block_name)?.handle),
            _ => None,
        });
        block.ok_or_else(|| crate::t!("The selected entity is not a block.").into_owned())
    }

    /// Carries out a command of the MEP tab.
    pub(super) fn mep_part(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        let lift = req.value("elevation", 0.0);
        let round = || Ok::<_, String>(RunSection::Round { diameter: size(req, "diameter")? });
        let box_of = || Ok::<_, String>(RunSection::Rectangular { width: size(req, "width")?, height: size(req, "height")? });
        let flex = |kind| {
            let path = smooth(&path_of(&req.points, lift)?);
            let own = path.iter().map(|p| stored(*p - path[0])).collect();
            let object = MepObject::Flex { kind, diameter: size(req, "diameter")?, path: own };
            Ok::<_, String>(vec![new(object, place(path[0], DVec3::X, DVec3::Z))])
        };
        // One at each point, turned by the angle given.
        let placed = |object: &dyn Fn() -> MepObject, lift: f64| {
            let (sin, cos) = req.value("rotation", 0.0).to_radians().sin_cos();
            let x = DVec3::new(cos, sin, 0.0);
            req.points.iter().map(|at| new(object(), place(*at + DVec3::Z * lift, x, DVec3::Z))).collect::<Vec<_>>()
        };
        let made = match req.command {
            "DUCTADD" => runs(&path_of(&req.points, lift)?, RunKind::Duct, box_of()?),
            "DUCTROUNDADD" => runs(&path_of(&req.points, lift)?, RunKind::Duct, round()?),
            "PIPEADD" => runs(&path_of(&req.points, lift)?, RunKind::Pipe, round()?),
            "CONDUITADD" => runs(&path_of(&req.points, lift)?, RunKind::Conduit, round()?),
            "CABLETRAYADD" => runs(&path_of(&req.points, lift)?, RunKind::CableTray, box_of()?),
            "DUCTFLEXADD" => flex(RunKind::Duct)?,
            "PIPEFLEXADD" => flex(RunKind::Pipe)?,
            "PLUMBINGLINEADD" => {
                let path = path_of(&req.points, lift)?;
                let line = |ends: &[DVec3]| {
                    let way = ends[1] - ends[0];
                    new(MepObject::PlumbingLine { length: way.length() }, along(ends[0], way.normalize()))
                };
                path.windows(2).map(line).collect()
            }
            "WIREADD" => path_of(&req.points, 0.0)?.windows(2).filter_map(|ends| wire(ends[0], ends[1])).collect(),
            "DEVICEADD" => {
                let block = self.picked_block(i, req)?;
                placed(&|| MepObject::Device { block, elevation: 0.0 }, 0.0)
            }
            "PANELADD" => {
                let block = self.picked_block(i, req)?;
                placed(&|| MepObject::Panel { block, elevation: 0.0, name: String::new() }, 0.0)
            }
            "MVPARTADD" => {
                let block = self.picked_block(i, req)?;
                placed(&|| MepObject::Equipment { block }, lift)
            }
            _ => {
                let document = &self.tabs[i].scene.session.document;
                let text = req.text("text").unwrap_or_default();
                let label = |run: &Handle| {
                    let distance = arch::run_length(document, *run)? / 2.0;
                    let object = MepObject::Label { run: *run, distance, text: text.to_string() };
                    Some(new(object, place(DVec3::ZERO, DVec3::X, DVec3::Z)))
                };
                req.objects[0].iter().filter_map(label).collect()
            }
        };
        if made.is_empty() {
            return Err(few_points());
        }
        self.add_toolset_parts(i, req, |document, metre, owner| {
            add_mep_objects(document, metre, Some(owner), &made).map_err(|error| error.to_string())
        })
    }

    /// Adds what `add` writes to the space worked in, as one undo step, and
    /// tells how many.
    pub(super) fn add_toolset_parts(
        &mut self,
        i: usize,
        req: &SurfaceRequest,
        add: impl FnOnce(&mut document::Document, f64, Handle) -> Result<Vec<Handle>, String>,
    ) -> Result<String, String> {
        self.push_undo_snapshot(i, req.command);
        let scene = &mut self.tabs[i].scene;
        let owner = scene.current_layout_block_handle_pub();
        let document = &mut scene.session.document;
        let metre = 1.0 / crate::entities::civil::metres_per_unit(document);
        let added = add(document, metre, owner)?;
        let changes: Vec<_> = added.iter().map(|handle| (*handle, ChangeKind::Added)).collect();
        scene.bump_entities(&changes);
        self.tabs[i].dirty = true;
        Ok(crate::tf!("{} object(s) created.", added.len()).into_owned())
    }
}
