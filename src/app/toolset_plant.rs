//! The commands of the Plant tab carried out.

use document::classes::plant::{add_plant_objects, NewPlantObject, PlantBlock, PlantObject, SteelProfile};
use glam::{DVec2, DVec3};

use crate::app::building::{outlined, place, stored};
use crate::app::toolset_mep::{along, path_of, size};
use crate::app::OpenCADStudio;
use crate::modules::plant::PROFILES;
use crate::modules::surface::command::SurfaceRequest;

/// The section `name` of `depth` and `width`, its walls as steel of that size
/// has them.
fn profile(name: &str, depth: f64, width: f64) -> SteelProfile {
    match PROFILES.iter().position(|known| *known == name) {
        Some(1) => SteelProfile::Wide { depth, width, web: depth * 0.05, flange: depth * 0.075 },
        Some(2) => SteelProfile::Round { diameter: depth, wall: depth * 0.05 },
        Some(3) => SteelProfile::Round { diameter: depth, wall: 0.0 },
        Some(4) => SteelProfile::Flat { depth, width },
        _ => SteelProfile::Wide { depth, width, web: depth * 0.03, flange: depth * 0.045 },
    }
}

impl OpenCADStudio {
    /// Carries out a command of the Plant tab.
    pub(super) fn plant_part(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        let new = |object, place| NewPlantObject { object, place };
        let level = |origin: DVec3, x: DVec3| place(origin, x, DVec3::Z);
        let lift = DVec3::Z * req.value("elevation", 0.0);
        let turned = || {
            let (sin, cos) = req.value("rotation", 0.0).to_radians().sin_cos();
            DVec3::new(cos, sin, 0.0)
        };
        let pair = || path_of(&req.points, lift.z).map(|path| (path[0], path[1]));
        let first = || req.points.first().copied().ok_or_else(crate::app::building::few_points);
        let tag = req.text("tag").unwrap_or_default().to_string();
        let made = match req.command {
            "PLANTPIPEADD" => {
                let (path, diameter) = (path_of(&req.points, lift.z)?, size(req, "diameter")?);
                let pipe = |ends: &[DVec3]| {
                    let way = ends[1] - ends[0];
                    new(PlantObject::Pipe { length: way.length(), diameter }, along(ends[0], way.normalize()))
                };
                path.windows(2).map(pipe).collect()
            }
            "PLANTSUPPORTADD" | "PLANTPARTADD" => {
                let (from, to) = pair()?;
                let kind = if req.command == "PLANTPARTADD" { PlantBlock::InlinePart } else { PlantBlock::Support };
                let object = PlantObject::Block { kind, block: self.picked_block(i, req)? };
                vec![new(object, along(from, (to - from).normalize()))]
            }
            "PLANTEQUIPMENTADD" => {
                let object = PlantObject::Block { kind: PlantBlock::Equipment, block: self.picked_block(i, req)? };
                vec![new(object, level(first()?, turned()))]
            }
            "PIDLINEADD" => {
                let path = path_of(&req.points, 0.0)?.into_iter().map(stored).collect();
                vec![new(PlantObject::Line { path, tag }, level(DVec3::ZERO, DVec3::X))]
            }
            "PIDASSETADD" | "PIDOFFPAGEADD" => {
                let (block, scale) = (self.picked_block(i, req)?, size(req, "scale")?);
                let off_page = req.command == "PIDOFFPAGEADD";
                let symbol = |at: &DVec3| {
                    new(PlantObject::Symbol { block, scale, off_page, tag: tag.clone() }, level(*at, turned()))
                };
                req.points.iter().map(symbol).collect()
            }
            "PLANTSTRUCTUREMEMBER" => {
                let (from, to) = pair()?;
                let way = (to - from).normalize();
                // The depth of a beam stands upright.
                let x = if way.z.abs() > 1.0 - 1e-9 { DVec3::X } else { (DVec3::Z - way * way.z).normalize() };
                let profile = profile(req.text("profile").unwrap_or_default(), size(req, "depth")?, size(req, "width")?);
                vec![new(PlantObject::Member { length: from.distance(to), profile }, place(from, x, way))]
            }
            "PLANTSTRUCTUREPLATE" | "PLANTSTRUCTUREGRATING" => {
                let (place, corners) = outlined(&req.points, 0.0)?;
                let outline = corners.iter().map(DVec2::to_array).collect();
                let grating = req.command == "PLANTSTRUCTUREGRATING";
                vec![new(PlantObject::Plate { outline, thickness: size(req, "thickness")?, grating }, place)]
            }
            "PLANTSTRUCTURERAILING" => {
                let (from, to) = pair()?;
                let object = PlantObject::Railing {
                    length: from.distance(to),
                    height: size(req, "height")?,
                    spacing: size(req, "spacing")?,
                };
                vec![new(object, along(from, (to - from).normalize()))]
            }
            _ => {
                let object = PlantObject::Footing {
                    length: size(req, "length")?,
                    width: size(req, "width")?,
                    depth: size(req, "depth")?,
                };
                vec![new(object, level(first()?, DVec3::X))]
            }
        };
        self.add_toolset_parts(i, req, |document, metre, owner| {
            add_plant_objects(document, metre, Some(owner), &made).map_err(|error| error.to_string())
        })
    }
}
