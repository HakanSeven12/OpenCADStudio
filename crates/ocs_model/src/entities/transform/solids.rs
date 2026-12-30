//! Solids, regions and bodies out of a block that a reference stretches.
//!
//! Their data places a body by a rotation and one scale. The library writes a
//! scale of its own for each direction there, which a sphere, a cone or a torus
//! cannot be read back from: the piece was there, with nothing in it. The body
//! is built again from its stretched faces instead.

use document::entities::acis::SatDocument;
use document::entities::AcisData;
use document::types::{Transform, Vector3};
use document::EntityType;

/// Give the solids among `pieces`, copies in order of those among `sources` moved by
/// `transform`, a body of their own where the transform stretches them. A body
/// that cannot be built again stays as the library left it.
pub(super) fn rebuild_stretched(
    sources: &[EntityType],
    pieces: &mut [EntityType],
    transform: &Transform,
) {
    if keeps_shape(transform) {
        return;
    }
    let bodies: Vec<_> = sources
        .iter()
        .filter_map(modelled)
        .map(|(acis, at)| (stretched(acis, transform), transform.apply(at)))
        .collect();
    let mut bodies = bodies.iter().cycle();
    for piece in pieces.iter_mut().filter(|piece| modelled(piece).is_some()) {
        let Some((Some(body), at)) = bodies.next() else {
            continue;
        };
        // The next copies of an array of references stand elsewhere.
        let shift = modelled(piece).map_or(Vector3::ZERO, |(_, placed)| placed - *at);
        let wires = match piece {
            EntityType::Solid3D(solid) => {
                solid.set_sat_document(body);
                std::mem::take(&mut solid.wires)
            }
            EntityType::Region(region) => {
                region.set_sat_document(body);
                std::mem::take(&mut region.wires)
            }
            EntityType::Body(sheet) => {
                sheet.set_sat_document(body);
                std::mem::take(&mut sheet.wires)
            }
            _ => continue,
        };
        // The wires stand in their place already.
        if shift != Vector3::ZERO {
            piece.as_entity_mut().apply_transform(&Transform::from_translation(shift));
        }
        match piece {
            EntityType::Solid3D(solid) => {
                solid.wires = wires;
                solid.point_of_reference = *at + shift;
            }
            EntityType::Region(region) => {
                region.wires = wires;
                region.point_of_reference = *at + shift;
            }
            EntityType::Body(sheet) => {
                sheet.wires = wires;
                sheet.point_of_reference = *at + shift;
            }
            _ => {}
        }
    }
}

fn modelled(entity: &EntityType) -> Option<(&AcisData, Vector3)> {
    match entity {
        EntityType::Solid3D(solid) => Some((&solid.acis_data, solid.point_of_reference)),
        EntityType::Region(region) => Some((&region.acis_data, region.point_of_reference)),
        EntityType::Body(body) => Some((&body.acis_data, body.point_of_reference)),
        _ => None,
    }
}

/// Whether `transform` keeps every angle: it turns, moves, mirrors and scales alike.
fn keeps_shape(transform: &Transform) -> bool {
    let [x, y, z] = [Vector3::UNIT_X, Vector3::UNIT_Y, Vector3::UNIT_Z]
        .map(|axis| transform.apply_rotation(axis));
    let size = x.dot(&x);
    let near = |value: f64, wanted: f64| (value - wanted).abs() <= 1e-9 * size;
    near(y.dot(&y), size)
        && near(z.dot(&z), size)
        && near(x.dot(&y), 0.0)
        && near(y.dot(&z), 0.0)
        && near(z.dot(&x), 0.0)
}

fn stretched(acis: &AcisData, transform: &Transform) -> Option<SatDocument> {
    let body = crate::entities::solid3d::acis_record(acis)?;
    let [x, y, z] = [Vector3::UNIT_X, Vector3::UNIT_Y, Vector3::UNIT_Z].map(|axis| {
        let to = transform.apply_rotation(axis);
        [to.x, to.y, to.z]
    });
    let origin = transform.apply(Vector3::ZERO);
    let matrix = ocs_solid::model::affine(x, y, z, [origin.x, origin.y, origin.z]);
    let moved = ocs_solid::model::transform(&body, &matrix).ok()?;
    crate::entities::acis_export::solid_to_sat(&moved)
}

#[cfg(test)]
mod tests {
    use super::super::explode_insert;
    use crate::entities::{acis_export::solid_to_sat, solid3d::acis_record};
    use document::entities::{Insert, Solid3D};
    use document::types::Vector3;
    use document::{Document, EntityType};
    use ocs_solid::model;

    #[test]
    fn round_solids_out_of_a_stretched_block_keep_their_shape() {
        let bodies = [
            ("sphere", model::make_sphere([4.0, 4.0, 0.0], 2.0).unwrap()),
            ("cone", model::make_frustum([4.0, 4.0, 0.0], 2.0, 2.0, 0.0, 5.0).unwrap()),
            ("cylinder", model::make_cylinder([4.0, 4.0, 0.0], 2.0, 5.0).unwrap()),
            ("torus", model::make_torus([4.0, 4.0, 0.0], 3.0, 1.0).unwrap()),
        ];
        for (name, body) in bodies {
            let mut solid = Solid3D::new();
            solid.set_sat_document(&solid_to_sat(&body).unwrap());
            let block = EntityType::Solid3D(Box::new(solid));
            for (x, y, z) in [(2.0, 1.0, 1.0), (-2.0, 3.0, 1.0)] {
                let mut insert = Insert::new("B", Vector3::new(20.0, 10.0, 0.0));
                insert.set_x_scale(x);
                insert.set_y_scale(y);
                insert.set_z_scale(z);
                insert.rotation = 0.5;
                insert.column_count = 2;
                insert.column_spacing = 40.0;
                let pieces = explode_insert(&Document::new(), &insert, vec![block.clone()]);
                assert_eq!(pieces.len(), 2);
                let wanted = model::volume(&body).unwrap().abs() * f64::abs(x * y * z);
                let middles = [0.0, 40.0].map(|along| {
                    let (sin, cos) = 0.5_f64.sin_cos();
                    let (px, py) = (4.0 * x + along, 4.0 * y);
                    [20.0 + px * cos - py * sin, 10.0 + px * sin + py * cos]
                });
                for (piece, middle) in pieces.iter().zip(middles) {
                    let EntityType::Solid3D(piece) = piece else {
                        panic!("{piece:?}");
                    };
                    let body = acis_record(&piece.acis_data)
                        .unwrap_or_else(|| panic!("the {name} is empty"));
                    let volume = model::volume(&body).unwrap().abs();
                    assert!((volume - wanted).abs() < 1e-3 * wanted, "{name}: {volume} {wanted}");
                    let (min, max) = model::bounds(&body).unwrap();
                    for k in 0..2 {
                        let at = (min[k] + max[k]) * 0.5;
                        assert!((at - middle[k]).abs() < 1e-3, "{name}: {min:?} {max:?}");
                    }
                }
            }
        }
    }
}
