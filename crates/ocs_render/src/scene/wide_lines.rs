//! Which way the wide lines look that an object draws. The points of a straight one do
//! not tell the plane its width lies in, and its wire tells no more than the object.

use super::convert::tessellate::polyline_band_width;
use super::model::wire_model::WireModel;
use super::render_graph::entity_render_block_uses;
use super::Scene;
use document::types::Vector3;
use document::{Document, EntityType, Handle};
use glam::DVec3;
use rustc_hash::FxHashMap;
use std::rc::Rc;

/// The normal of the plane a wide line lies in.
#[derive(Clone, Copy, Debug)]
pub(super) struct BandLooks {
    pub normal: DVec3,
    /// Not so for one of a block that has others along it in another plane.
    pub sure: bool,
}

pub(super) struct WideLines<'a> {
    document: &'a Document,
    /// The normals of the wide lines of a block, each once, as the block has them.
    blocks: FxHashMap<Handle, Rc<[DVec3]>>,
    /// Those of the object asked for last: its wires follow each other.
    last: (Handle, Rc<[DVec3]>),
}

impl<'a> WideLines<'a> {
    pub fn of(document: &'a Document) -> Self {
        Self {
            document,
            blocks: FxHashMap::default(),
            last: (Handle::NULL, Rc::from([])),
        }
    }

    /// Which way the wide line `wire` looks, if its object tells.
    pub fn looks(&mut self, wire: &WireModel) -> Option<BandLooks> {
        let handle = Scene::handle_from_wire_name(&wire.name)?;
        if self.last.0 != handle {
            let entity = self.document.get_entity(handle)?;
            self.last = (handle, self.normals(entity).into());
        }
        let points = (0..wire.points.len()).map(|i| wire.point_world(i, 0.0));
        let mut points = points.filter(|at| at.is_finite());
        let along = (points.next().zip(points.next_back()))
            .map_or(DVec3::ZERO, |(a, b)| (b - a).normalize_or_zero());
        let across = |normal: &&DVec3| normal.dot(along).abs() < 1e-3;
        let mut normals = self.last.1.iter().filter(across);
        let normal = *normals.next()?;
        let sure = normals.next().is_none();
        Some(BandLooks { normal, sure })
    }

    /// The normals of the planes the wide lines of `entity` lie in, each once.
    fn normals(&mut self, entity: &EntityType) -> Vec<DVec3> {
        let own = match entity {
            EntityType::LwPolyline(line) => Some(line.normal),
            EntityType::Polyline2D(line) => Some(line.normal),
            EntityType::Underlay(sheet) => Some(sheet.normal),
            _ => None,
        };
        if let Some(normal) = own {
            let wide = matches!(entity, EntityType::Underlay(_))
                || polyline_band_width(entity, true) > 0.0;
            let normal = DVec3::new(normal.x, normal.y, normal.z).try_normalize();
            return normal.filter(|_| wide).into_iter().collect();
        }
        let mut normals = Vec::new();
        for place in entity_render_block_uses(self.document, entity, 1.0) {
            if !place.active {
                continue;
            }
            let placed = place.insert.get_transform();
            // A plane goes as two lines in it do, however the reference is stretched.
            let turned = |line: DVec3| {
                let line = placed.apply_rotation(Vector3::new(line.x, line.y, line.z));
                DVec3::new(line.x, line.y, line.z)
            };
            for normal in self.of_block(place.block, &place.insert.block_name).iter() {
                let (a, b) = normal.any_orthonormal_pair();
                if let Some(normal) = turned(a).cross(turned(b)).try_normalize() {
                    add(&mut normals, normal);
                }
            }
        }
        normals
    }

    fn of_block(&mut self, block: Handle, name: &str) -> Rc<[DVec3]> {
        if let Some(normals) = self.blocks.get(&block) {
            return normals.clone();
        }
        // One that comes back to itself adds nothing there.
        self.blocks.insert(block, Rc::from([]));
        let document = self.document;
        let members = document
            .block_records
            .get(name)
            .map(|record| &record.entity_handles);
        let mut normals = Vec::new();
        for member in members.into_iter().flatten() {
            if let Some(entity) = document.get_entity(*member) {
                (self.normals(entity).into_iter()).for_each(|normal| add(&mut normals, normal));
            }
        }
        let normals: Rc<[DVec3]> = normals.into();
        self.blocks.insert(block, normals.clone());
        normals
    }
}

/// Adds a normal that is not there yet, whichever side it looks to.
fn add(normals: &mut Vec<DVec3>, normal: DVec3) {
    if normals
        .iter()
        .all(|other| other.dot(normal).abs() < 1.0 - 1e-6)
    {
        normals.push(normal);
    }
}
