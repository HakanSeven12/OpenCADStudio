//! Blocks that are the same part. An imported assembly can hold a part several
//! times, each in a block of its own: "NUT", "NUT_1", "NUT_2". They are one
//! item of the parts list when their names differ in that number only and
//! their solids have one shape, wherever it lies in the block.

use super::*;
use crate::scene::MeshLodSet;

/// `name` without the number told apart by: `_1`, `-02`, `:3`, `(4)`, `.005`.
/// A longer number, or one after a space, can be a size or a grade.
fn plain_name(name: &str) -> &str {
    let name = name.trim();
    let digits = |text: &str| text.len() - text.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let plain = match name.strip_suffix(')') {
        Some(inner) => {
            let n = digits(inner);
            inner[..inner.len() - n].strip_suffix('(').filter(|_| (1..=3).contains(&n))
        }
        None => {
            let n = digits(name);
            let (front, number) = name.split_at(name.len() - n);
            let padded = n == 3 && number.starts_with('0');
            match front.chars().last() {
                Some('_' | '-' | ':') if (1..=2).contains(&n) || padded => Some(&front[..front.len() - 1]),
                Some('.') if padded => Some(&front[..front.len() - 1]),
                _ => None,
            }
        }
    };
    plain.map(str::trim_end).filter(|plain| !plain.is_empty()).unwrap_or(name)
}

/// What tells a block's solids from others, however they are turned.
pub(super) struct Shape {
    /// Points of the solids themselves, not of the facets they are drawn with.
    points: Vec<DVec3>,
    middle: DVec3,
    /// From the middle to the farthest point.
    size: f64,
    volume: f64,
}

impl Shape {
    fn new(points: Vec<DVec3>, volume: f64) -> Option<Self> {
        let middle = points.iter().sum::<DVec3>() / points.len().max(1) as f64;
        let size = points.iter().map(|p| p.distance(middle)).fold(0.0, f64::max);
        (size > 0.0 && size.is_finite()).then_some(Self { points, middle, size, volume })
    }

    /// Whether turning and moving `other` makes it this shape. A mirrored one
    /// is another part.
    pub(super) fn same_as(&self, other: &Shape) -> bool {
        let near = self.size * 1e-4;
        if self.points.len() != other.points.len()
            || (self.size - other.size).abs() > near
            // Some volumes are those of the facets, which are not turned with the solid.
            || (self.volume - other.volume).abs() > self.volume * 0.02
        {
            return false;
        }
        let from = |shape: &Shape| shape.points.iter().map(|p| *p - shape.middle).collect::<Vec<_>>();
        let (mine, others) = (from(self), from(other));
        // Two corners that tell how the shape is turned.
        let first = mine.iter().copied().max_by(|a, b| a.length_squared().total_cmp(&b.length_squared())).unwrap_or_default();
        let second = mine
            .iter()
            .copied()
            .max_by(|a, b| first.cross(*a).length_squared().total_cmp(&first.cross(*b).length_squared()))
            .unwrap_or_default();
        // All on one line: a round part, with nothing beside its axis.
        let Some(own_axes) = axes(first, second).filter(|_| first.cross(second).length() > first.length() * near) else {
            let line = first.normalize_or_zero();
            let along = |points: &[DVec3], line: DVec3| {
                let mut at: Vec<f64> = points.iter().map(|p| p.dot(line)).collect();
                at.sort_by(f64::total_cmp);
                at
            };
            let far = others.iter().copied().max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
            let its = far.unwrap_or_default().normalize_or_zero();
            let own = along(&mine, line);
            return others.iter().all(|p| p.cross(its).length() <= near)
                && [its, -its].iter().any(|its| own.iter().zip(along(&others, *its)).all(|(a, b)| (a - b).abs() <= near));
        };
        let cell = |p: DVec3| (p / near).floor().as_i64vec3();
        let mut cells: FxHashMap<glam::I64Vec3, Vec<DVec3>> = FxHashMap::default();
        for p in &others {
            cells.entry(cell(*p)).or_default().push(*p);
        }
        let there = |p: DVec3| {
            let at = cell(p);
            (0..27).any(|k| {
                let beside = at + glam::I64Vec3::new(k % 3 - 1, k / 3 % 3 - 1, k / 9 - 1);
                cells.get(&beside).is_some_and(|some| some.iter().any(|q| q.distance(p) <= near))
            })
        };
        let long = |p: &DVec3, as_long: DVec3| (p.length() - as_long.length()).abs() <= near;
        let apart = first.distance(second);
        let seconds: Vec<DVec3> = others.iter().copied().filter(|p| long(p, second)).collect();
        // A shape with very many equal corners is given up, and stays apart.
        let mut tries = 0;
        for a in others.iter().copied().filter(|p| long(p, first)) {
            for b in seconds.iter().copied().filter(|b| (a.distance(*b) - apart).abs() <= near) {
                tries += 1;
                if tries > 4000 {
                    return false;
                }
                let Some(axes) = axes(a, b) else {
                    continue;
                };
                let turn = axes * own_axes.transpose();
                if mine.iter().all(|p| there(turn * *p)) {
                    return true;
                }
            }
        }
        false
    }
}

/// Axes at right angles, the first along `a`, the second towards `b`.
fn axes(a: DVec3, b: DVec3) -> Option<glam::DMat3> {
    let x = a.try_normalize()?;
    let z = x.cross(b);
    let z = (z.length() > a.length() * 1e-6).then(|| z.normalize())?;
    Some(glam::DMat3::from_cols(x, z.cross(x), z))
}

/// The points that tell a solid's shape: the corners of its faces, and for each
/// round edge the two on its axis as far from the centre as its radius. Corners
/// on a round edge are left out, as one can be where the edge merely starts. A
/// mesh that is no solid has its own corners.
fn points_of(mesh: &MeshLodSet) -> Option<Vec<DVec3>> {
    if let Some(snaps) = mesh.brep_snaps.as_ref().filter(|snaps| !snaps.points.is_empty()) {
        let circles: Vec<(DVec3, DVec3, f64)> =
            snaps.circles.iter().map(|(centre, normal, radius)| (DVec3::from(*centre), DVec3::from(*normal), *radius)).collect();
        let on_a_circle = |p: DVec3| {
            circles.iter().any(|(centre, normal, radius)| {
                let (from, near) = (p - *centre, radius * 1e-5);
                from.dot(*normal).abs() <= near && (from.length() - radius).abs() <= near
            })
        };
        let corners = snaps
            .points
            .iter()
            .filter(|(_, hint)| matches!(hint, crate::scene::model::wire_model::SnapHint::Vertex))
            .map(|(p, _)| DVec3::from(*p))
            .filter(|p| !on_a_circle(*p));
        let rims = circles.iter().flat_map(|(centre, normal, radius)| [*centre + *normal * *radius, *centre - *normal * *radius]);
        return Some(corners.chain(rims).collect());
    }
    let mesh = mesh.geometry_lods().first()?;
    let mut seen = FxHashSet::default();
    let corner = |k: &u32| {
        let low = mesh.verts_low.get(*k as usize).copied().unwrap_or_default();
        mesh.verts.get(*k as usize).map(|high| glam::Vec3::from(*high).as_dvec3() + glam::Vec3::from(low).as_dvec3())
    };
    let corners: Option<Vec<DVec3>> = mesh.indices.iter().map(corner).collect();
    let mut corners = corners?;
    corners.retain(|p| p.is_finite() && seen.insert(p.to_array().map(f64::to_bits)));
    Some(corners)
}

impl Scene {
    /// The telling points of the solids in `block`, with those of the blocks
    /// it places, and their volume; `None` when one is not known.
    fn block_points(&self, block: &str, open: &mut Vec<Handle>) -> Option<(Vec<DVec3>, f64)> {
        /// More than these are not compared.
        const MOST: usize = 500_000;
        let doc = &self.session.document;
        let record = doc.block_records.get(block)?;
        if open.contains(&record.handle) {
            return None;
        }
        open.push(record.handle);
        let (mut found, mut volume) = (Vec::new(), 0.0);
        for entity in record.entity_handles.iter().filter_map(|handle| doc.get_entity(*handle)) {
            if entity.common().invisible {
                continue;
            }
            if draws_through_mesh_cache(entity) {
                let mesh = self.models.block_meshes.get(&entity.common().handle)?;
                found.extend(points_of(mesh)?);
                volume += mesh.metrics.volume;
            } else if let EntityType::Insert(insert) = entity {
                let base = doc.block_records.get(&insert.block_name).map(|record| record.base_point)?;
                let (inside, its_volume) = self.block_points(&insert.block_name, open)?;
                let copies = copy_transforms(insert);
                if copies.is_empty() || inside.len().saturating_mul(copies.len()) > MOST {
                    return None;
                }
                for copy in copies {
                    let place = |p: DVec3| {
                        let q = copy.apply(document::types::Vector3::new(p.x - base.x, p.y - base.y, p.z - base.z));
                        DVec3::new(q.x, q.y, q.z)
                    };
                    let origin = place(DVec3::ZERO);
                    let [x, y, z] = [DVec3::X, DVec3::Y, DVec3::Z].map(|axis| place(axis) - origin);
                    volume += its_volume * x.cross(y).dot(z).abs();
                    found.extend(inside.iter().map(|p| place(*p)));
                }
            }
            if found.len() > MOST {
                return None;
            }
        }
        open.pop();
        Some((found, volume))
    }

    /// For each of `lines` the first line that is the same part: its own place
    /// when none before it is.
    pub(super) fn same_lines(&self, lines: &[Line]) -> Vec<usize> {
        let doc = &self.session.document;
        let names: FxHashMap<Handle, &str> =
            doc.block_records.iter().map(|record| (record.handle, record.name.as_str())).collect();
        let mut alike: FxHashMap<(String, bool), Vec<usize>> = FxHashMap::default();
        for (k, line) in lines.iter().enumerate() {
            let name = names.get(&line.block).copied().unwrap_or_default();
            alike.entry((plain_name(name).to_lowercase(), line.assembly)).or_default().push(k);
        }
        let mut first: Vec<usize> = (0..lines.len()).collect();
        for some in alike.into_values().filter(|some| some.len() > 1) {
            let mut different: Vec<(usize, Shape)> = Vec::new();
            for k in some {
                let block = names.get(&lines[k].block).copied().unwrap_or_default();
                let shape = self.block_points(block, &mut Vec::new()).and_then(|(points, volume)| Shape::new(points, volume));
                let Some(shape) = shape else {
                    continue;
                };
                match different.iter().find(|(_, known)| known.same_as(&shape)) {
                    Some((known, _)) => first[k] = *known,
                    None => different.push((k, shape)),
                }
            }
        }
        first
    }
}

/// Where an insert places each copy of its block; none for an array too large
/// to go through.
fn copy_transforms(insert: &document::entities::Insert) -> Vec<document::types::Transform> {
    if copies(insert) == 1 {
        return vec![insert.get_transform()];
    }
    insert
        .array_points()
        .into_iter()
        .map(|point| {
            let mut one = insert.clone();
            (one.insert_point, one.row_count, one.column_count) = (point, 1, 1);
            one.get_transform()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_number_of_a_copy_is_left_out_of_a_name() {
        for (name, plain) in [
            ("NUT", "NUT"),
            ("NUT_1", "NUT"),
            ("NUT-02", "NUT"),
            ("NUT:3", "NUT"),
            ("NUT (4)", "NUT"),
            ("NUT.005", "NUT"),
            // Sizes and grades.
            ("M16", "M16"),
            ("M12 8.8", "M12 8.8"),
            ("BOLT M12-10.9", "BOLT M12-10.9"),
            ("PLATE 2", "PLATE 2"),
            ("AISI-304", "AISI-304"),
            ("_1", "_1"),
        ] {
            assert_eq!(plain_name(name), plain, "{name}");
        }
    }

    use crate::scene::model::solid_model as solids;

    /// A solid as it is drawn, turned by `turn` and moved.
    fn shape(body: &ocs_solid::model::Brep, turn: glam::DMat3) -> Shape {
        let [x, y, z] = [turn.x_axis, turn.y_axis, turn.z_axis].map(|axis| axis.to_array());
        let body = solids::placed(body, x, y, z, [900.0, -40.0, 7.0]).unwrap();
        let (mesh, _, _) = solids::display_from_solid(&body, [1.0; 4], 1.0, None, [0; 2], None).unwrap();
        Shape::new(points_of(&mesh).unwrap(), mesh.metrics.volume).unwrap()
    }

    fn turned() -> glam::DMat3 {
        glam::DMat3::from_euler(glam::EulerRot::XYZ, 0.4, 1.1, -2.0)
    }

    /// A six-sided head on a round shank `length` long.
    fn bolt(length: f64) -> ocs_solid::model::Brep {
        let head = solids::pyramid_frustum_solid([0.0; 3], 12.0, 12.0, 8.0, 6).unwrap();
        let shank = solids::cylinder_solid([0.0, 0.0, -length], 5.0, length + 2.0).unwrap();
        solids::boolean(solids::Bool::Union, &head, &shank).unwrap()
    }

    #[test]
    fn a_round_part_is_the_same_however_it_is_turned() {
        let one = shape(&bolt(40.0), glam::DMat3::IDENTITY);
        for turn in [turned(), glam::DMat3::from_rotation_z(0.1), glam::DMat3::from_rotation_x(std::f64::consts::PI)] {
            assert!(one.same_as(&shape(&bolt(40.0), turn)));
            assert!(!one.same_as(&shape(&bolt(40.1), turn)));
        }
        // Nothing beside the axis.
        let bar = |radius| solids::cylinder_solid([0.0; 3], radius, 30.0).unwrap();
        assert!(shape(&bar(4.0), glam::DMat3::IDENTITY).same_as(&shape(&bar(4.0), turned())));
        assert!(!shape(&bar(4.0), glam::DMat3::IDENTITY).same_as(&shape(&bar(4.1), turned())));
    }

    #[test]
    fn a_mirrored_part_is_another_one() {
        // A plate with a hole near one corner and a boss near the next.
        let plate = solids::box_solid([0.0; 3], 80.0, 50.0, 6.0).unwrap();
        let hole = solids::cylinder_solid([30.0, 15.0, -10.0], 4.0, 20.0).unwrap();
        let boss = solids::cylinder_solid([-30.0, 15.0, 0.0], 5.0, 12.0).unwrap();
        let plate = solids::boolean(solids::Bool::Subtract, &plate, &hole).unwrap();
        let plate = solids::boolean(solids::Bool::Union, &plate, &boss).unwrap();
        let one = shape(&plate, glam::DMat3::IDENTITY);
        assert!(one.same_as(&shape(&plate, turned())));
        let other = solids::mirrored(&plate, 0, [0.0; 3]).unwrap();
        assert!(!one.same_as(&shape(&other, glam::DMat3::IDENTITY)));
        assert!(!one.same_as(&shape(&other, turned())));
    }
}
