//! Finds copies of a group of objects by their geometry: moved, turned,
//! mirrored and, if wanted, scaled (BSEARCH, #6450).
//!
//! Each object is reduced to the points that define it and to what does not
//! change with its place (its kind, the length of its lists, its text). Two
//! points of the group, both of the same object where one has two, fix a
//! placement at each candidate; the rest of the group must then be there.

use document::{Document, EntityType, Handle};
use glam::DVec2;
use rustc_hash::{FxHashMap, FxHashSet};

/// Where a copy lies: `at = origin + size * turn(mirror(p))`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub origin: DVec2,
    /// Radians, after the mirroring.
    pub angle: f64,
    pub size: f64,
    /// Mirrored across the X axis first.
    pub mirrored: bool,
}

impl Placement {
    pub const HERE: Self = Self { origin: DVec2::ZERO, angle: 0.0, size: 1.0, mirrored: false };

    fn turned(&self, p: DVec2) -> DVec2 {
        let p = if self.mirrored { DVec2::new(p.x, -p.y) } else { p };
        DVec2::from_angle(self.angle).rotate(p) * self.size
    }

    pub fn apply(&self, p: DVec2) -> DVec2 {
        self.origin + self.turned(p)
    }

    /// `p` placed by `inner`, then by `self`.
    pub fn after(&self, inner: &Self) -> Self {
        Self {
            origin: self.apply(inner.origin),
            angle: if self.mirrored { self.angle - inner.angle } else { self.angle + inner.angle },
            size: self.size * inner.size,
            mirrored: self.mirrored != inner.mirrored,
        }
    }

    /// The placement that takes `from` to `to`, if any does.
    fn between(from: [DVec2; 2], to: [DVec2; 2], mirrored: bool) -> Option<Self> {
        let (a, b) = (from[1] - from[0], to[1] - to[0]);
        let size = b.length() / a.length();
        if !size.is_finite() || size <= 0.0 {
            return None;
        }
        let a = if mirrored { DVec2::new(a.x, -a.y) } else { a };
        let mut placed = Self { origin: DVec2::ZERO, angle: b.to_angle() - a.to_angle(), size, mirrored };
        placed.origin = to[0] - placed.apply(from[0]);
        Some(placed)
    }
}

/// One copy found: its objects, and where it lies seen from the group
/// searched for.
#[derive(Clone, Debug)]
pub struct Found {
    pub handles: Vec<Handle>,
    pub placement: Placement,
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub scaled: bool,
    pub mirrored: bool,
    /// The largest distance between a point and its place, as a part of the
    /// size of the group.
    pub tolerance: f64,
    /// Only objects on the same layer, with the same color and linetype.
    pub properties: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { scaled: false, mirrored: true, tolerance: 1.0e-3, properties: true }
    }
}

/// An object as the search sees it.
struct Shape {
    handle: Handle,
    /// What has to agree: the kind, the counts, the text, the properties.
    key: String,
    points: Vec<DVec2>,
    /// Lengths that grow with the size (a radius, a text height).
    lengths: Vec<f64>,
}

fn shape(document: &Document, entity: &EntityType, properties: bool) -> Option<Shape> {
    let at = |v: &document::types::Vector3| DVec2::new(v.x, v.y);
    let flat = |n: &document::types::Vector3| n.x.abs() < 1.0e-9 && n.y.abs() < 1.0e-9 && n.z > 0.0;
    let mut lengths = Vec::new();
    let (kind, points) = match entity {
        EntityType::Line(line) => ("LINE".to_string(), vec![at(&line.start), at(&line.end)]),
        EntityType::Point(point) => ("POINT".to_string(), vec![at(&point.location)]),
        EntityType::Circle(circle) => {
            lengths.push(circle.radius);
            ("CIRCLE".to_string(), vec![at(&circle.center)])
        }
        EntityType::Arc(arc) if flat(&arc.normal) => {
            let on = |angle: f64| at(&arc.center) + DVec2::from_angle(angle) * arc.radius;
            let sweep = (arc.end_angle - arc.start_angle).rem_euclid(std::f64::consts::TAU);
            let points = vec![on(arc.start_angle), on(arc.end_angle), on(arc.start_angle + sweep * 0.5)];
            ("ARC".to_string(), points)
        }
        EntityType::Ellipse(ellipse) if flat(&ellipse.normal) => {
            let major = at(&ellipse.major_axis);
            let minor = major.perp() * ellipse.minor_axis_ratio;
            let on = |t: f64| at(&ellipse.center) + major * t.cos() + minor * t.sin();
            let sweep = ellipse.end_parameter - ellipse.start_parameter;
            // A whole one starts anywhere: its axes say it all.
            let points = if sweep.abs() >= std::f64::consts::TAU - 1.0e-6 {
                (0..4).map(|quarter| on(f64::from(quarter) * std::f64::consts::FRAC_PI_2)).collect()
            } else {
                [0.0, 1.0, 0.5, 0.25, 0.75].map(|part| on(ellipse.start_parameter + sweep * part)).to_vec()
            };
            ("ELLIPSE".to_string(), points)
        }
        EntityType::LwPolyline(line) if flat(&line.normal) => {
            let corner = |i: usize| DVec2::new(line.vertices[i].location.x, line.vertices[i].location.y);
            let count = line.vertices.len();
            let mut points: Vec<DVec2> = (0..count).map(corner).collect();
            let spans = if line.is_closed { count } else { count.saturating_sub(1) };
            for i in 0..spans {
                let bulge = line.vertices[i].bulge;
                if bulge != 0.0 {
                    let (a, b) = (corner(i), corner((i + 1) % count));
                    points.push((a + b) * 0.5 - (b - a).perp() * 0.5 * bulge);
                }
            }
            lengths.extend(line.vertices.iter().map(|v| v.start_width + v.end_width).filter(|w| *w > 0.0).take(1));
            (format!("LWPOLYLINE {count} {}", line.is_closed), points)
        }
        EntityType::Polyline3D(line) => (
            format!("POLYLINE {}", line.flags.closed),
            line.vertices.iter().map(|v| at(&v.position)).collect(),
        ),
        EntityType::Polyline2D(line) => (
            format!("POLYLINE2D {}", line.is_closed()),
            line.vertices.iter().map(|v| at(&v.location)).collect(),
        ),
        EntityType::Spline(spline) => {
            let points = if spline.control_points.is_empty() { &spline.fit_points } else { &spline.control_points };
            (format!("SPLINE {}", spline.degree), points.iter().map(at).collect())
        }
        EntityType::Solid(solid) if flat(&solid.normal) => (
            "SOLID".to_string(),
            [&solid.first_corner, &solid.second_corner, &solid.third_corner, &solid.fourth_corner].map(at).to_vec(),
        ),
        EntityType::Text(text) if flat(&text.normal) => {
            lengths.push(text.height);
            let start = at(&text.insertion_point);
            (format!("TEXT {}", text.value), vec![start, start + DVec2::from_angle(text.rotation) * text.height])
        }
        EntityType::MText(text) => {
            lengths.push(text.height);
            let start = at(&text.insertion_point);
            (format!("MTEXT {}", text.value), vec![start, start + DVec2::from_angle(text.rotation) * text.height])
        }
        EntityType::Insert(insert) => {
            let placed = crate::entities::block_ref::insert_transform(document, insert);
            let on = |x: f64, y: f64| at(&placed.apply(document::types::Vector3::new(x, y, 0.0)));
            let values: Vec<&str> = insert.attributes.iter().map(|attribute| attribute.value.as_str()).collect();
            let key = format!(
                "INSERT {} {} {} {}",
                insert.block_name.to_uppercase(),
                insert.column_count,
                insert.row_count,
                values.join("\u{1}")
            );
            (key, vec![on(0.0, 0.0), on(1.0, 0.0), on(0.0, 1.0)])
        }
        EntityType::Hatch(hatch) if flat(&hatch.normal) => {
            let mut points = Vec::new();
            for path in &hatch.paths {
                for edge in &path.edges {
                    use document::entities::BoundaryEdge as Edge;
                    let two = |v: &document::types::Vector2| DVec2::new(v.x, v.y);
                    match edge {
                        Edge::Line(line) => points.extend([two(&line.start), two(&line.end)]),
                        Edge::CircularArc(arc) => points.push(two(&arc.center)),
                        Edge::EllipticArc(arc) => points.push(two(&arc.center)),
                        Edge::Spline(spline) => {
                            points.extend(spline.control_points.iter().map(|v| DVec2::new(v.x, v.y)));
                        }
                        Edge::Polyline(line) => points.extend(line.vertices.iter().map(|v| DVec2::new(v.x, v.y))),
                    }
                }
            }
            (format!("HATCH {} {}", hatch.pattern.name.to_uppercase(), hatch.paths.len()), points)
        }
        _ => return None,
    };
    if points.is_empty() || !points.iter().all(|p| p.is_finite()) {
        return None;
    }
    let mut key = format!("{kind} #{} {}", points.len(), lengths.len());
    if properties {
        let common = entity.common();
        key += &format!(" {} {:?} {}", common.layer.to_uppercase(), common.color, common.linetype.to_uppercase());
    }
    Some(Shape { handle: entity.common().handle, key, points, lengths })
}

/// Whether `shape` placed by `at` is `other`: the points in any order, since a
/// line or a polyline may run the other way.
fn fits(shape: &Shape, at: &Placement, other: &Shape, room: f64) -> bool {
    if shape.points.len() != other.points.len()
        || shape.lengths.iter().zip(&other.lengths).any(|(a, b)| (a * at.size - b).abs() > room)
    {
        return false;
    }
    let mut free: Vec<DVec2> = other.points.clone();
    shape.points.iter().all(|p| {
        let p = at.apply(*p);
        let near = free.iter().position(|q| p.distance_squared(*q) <= room * room);
        near.map(|index| free.swap_remove(index)).is_some()
    })
}

/// The objects a search can compare, and how many of `handles` it cannot.
pub fn comparable(document: &Document, handles: &[Handle]) -> (Vec<Handle>, usize) {
    let known: Vec<Handle> = handles
        .iter()
        .copied()
        .filter(|handle| document.get_entity(*handle).is_some_and(|entity| shape(document, entity, false).is_some()))
        .collect();
    let left = handles.len() - known.len();
    (known, left)
}

/// What a search compares: the group, and the candidates by their key.
struct Search<'a> {
    group: &'a [Shape],
    others: &'a [Shape],
    by_key: FxHashMap<&'a str, Vec<usize>>,
    /// Copies may be mirrored.
    mirrored: bool,
    /// Copies may have another size.
    scaled: bool,
    /// The size of the group.
    extent: f64,
    /// The largest distance between a point and its place.
    room: f64,
}

impl Search<'_> {
    /// How many candidates have the key of `shape`.
    fn rarity(&self, shape: &Shape) -> usize {
        self.by_key.get(shape.key.as_str()).map_or(0, Vec::len)
    }

    /// The candidates with the key of the group's object at `index`.
    fn same(&self, index: usize) -> impl Iterator<Item = &Shape> {
        let others: &[Shape] = self.others;
        self.by_key.get(self.group[index].key.as_str()).into_iter().flatten().map(move |&i| &others[i])
    }

    /// The placements that take the points `from` of the group to `to`.
    fn consider(&self, from: [DVec2; 2], to: [DVec2; 2], placements: &mut Vec<Placement>) {
        let (want, have) = (from[0].distance(from[1]), to[0].distance(to[1]));
        if have <= self.room || (!self.scaled && (want - have).abs() > self.room * 2.0) {
            return;
        }
        for mirror in [false, true] {
            if mirror && !self.mirrored {
                continue;
            }
            if let Some(mut at) = Placement::between(from, to, mirror) {
                if !self.scaled {
                    at.size = 1.0;
                    at.origin = DVec2::ZERO;
                    at.origin = to[0] - at.apply(from[0]);
                }
                placements.push(at);
            }
        }
    }

    /// Where the group may lie, by two points of it at each candidate.
    fn placements(&self) -> Vec<Placement> {
        let group = self.group;
        // The two points that fix a placement: the farthest of one object, the
        // rarest first, else of two objects.
        let mut order: Vec<usize> = (0..group.len()).collect();
        order.sort_by_key(|&index| self.rarity(&group[index]));
        let farthest = |shape: &Shape| {
            let mut best = (0, 0, 0.0);
            for a in 0..shape.points.len() {
                for b in a + 1..shape.points.len() {
                    let d = shape.points[a].distance(shape.points[b]);
                    if d > best.2 {
                        best = (a, b, d);
                    }
                }
            }
            best
        };
        let single = order.iter().copied().find(|&index| farthest(&group[index]).2 > self.room * 10.0);
        let mut placements: Vec<Placement> = Vec::new();
        if let Some(index) = single {
            let (a, b, _) = farthest(&group[index]);
            let from = [group[index].points[a], group[index].points[b]];
            for other in self.same(index) {
                for (i, p) in other.points.iter().enumerate() {
                    for (j, q) in other.points.iter().enumerate() {
                        if i != j {
                            self.consider(from, [*p, *q], &mut placements);
                        }
                    }
                }
            }
        } else {
            // Circles, points and texts only: their centers.
            let first = order[0];
            let origin = group[first].points[0];
            let second = order[1..]
                .iter()
                .copied()
                .max_by(|&a, &b| group[a].points[0].distance(origin).total_cmp(&group[b].points[0].distance(origin)))
                .filter(|&index| group[index].points[0].distance(origin) > self.room);
            match second {
                Some(second) => {
                    let from = [origin, group[second].points[0]];
                    for a in self.same(first) {
                        for b in self.same(second) {
                            if a.handle != b.handle {
                                self.consider(from, [a.points[0], b.points[0]], &mut placements);
                            }
                        }
                    }
                }
                // One round object: it has a place and a size, no direction.
                None => {
                    for other in self.same(first) {
                        let size = match (group[first].lengths.first(), other.lengths.first()) {
                            (Some(a), Some(b)) if self.scaled && *a > 0.0 => b / a,
                            _ => 1.0,
                        };
                        placements.push(Placement { origin: other.points[0] - origin * size, size, ..Placement::HERE });
                    }
                }
            }
        }
        placements
    }

    /// The groups that lie at `placements`. `pattern` is the group itself.
    fn matches(&self, pattern: &[Handle], mut placements: Vec<Placement>) -> Vec<Found> {
        let (group, others, extent) = (self.group, self.others, self.extent);
        // The candidates by the cell their first point is in; a point is looked
        // for in the cells around it.
        let cell = (extent * 0.05).max(self.room * 4.0);
        let place = |p: DVec2| ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64);
        let mut grid: FxHashMap<(i64, i64), Vec<usize>> = FxHashMap::default();
        for (index, other) in others.iter().enumerate() {
            for p in &other.points {
                let list = grid.entry(place(*p)).or_default();
                if list.last() != Some(&index) {
                    list.push(index);
                }
            }
        }
        // As it lies first, then unmirrored, so that a symmetric group is not
        // called mirrored.
        let here = |at: &Placement| (at.angle.sin().abs() + (1.0 - at.angle.cos()).abs() + at.origin.length() / extent.max(1.0e-12)) < 1.0e-6;
        placements.sort_by_key(|at| (at.mirrored, !here(at)));
        let mut used: FxHashSet<usize> = FxHashSet::default();
        let mut found: Vec<Found> = Vec::new();
        let own: FxHashSet<Handle> = pattern.iter().copied().collect();
        for at in &placements {
            let room = self.room * at.size.max(1.0);
            let mut members: Vec<usize> = Vec::with_capacity(group.len());
            for shape in group {
                let (x, y) = place(at.apply(shape.points[0]));
                let hit = (-1..=1)
                    .flat_map(|dx| (-1..=1).map(move |dy| (x + dx, y + dy)))
                    .filter_map(|key| grid.get(&key))
                    .flatten()
                    .copied()
                    .find(|index| {
                        let other = &others[*index];
                        !used.contains(index) && !members.contains(index) && other.key == shape.key && fits(shape, at, other, room)
                    });
                match hit {
                    Some(index) => members.push(index),
                    None => break,
                }
            }
            if members.len() < group.len() {
                continue;
            }
            let handles: Vec<Handle> = members.iter().map(|&index| others[index].handle).collect();
            // A copy made of a part of the group itself is none.
            let shared = handles.iter().filter(|handle| own.contains(handle)).count();
            if shared != 0 && shared != own.len() {
                continue;
            }
            used.extend(members);
            found.push(Found { handles, placement: *at });
        }
        found
    }
}

/// The groups among `candidates` with the geometry of `pattern`. No object is
/// in two groups. The pattern itself is found too when it is a candidate.
pub fn find_copies(document: &Document, pattern: &[Handle], candidates: &[Handle], options: &Options) -> Vec<Found> {
    let shapes = |handles: &[Handle]| -> Vec<Shape> {
        handles
            .iter()
            .filter_map(|handle| shape(document, document.get_entity(*handle)?, options.properties))
            .collect()
    };
    let (group, others) = (shapes(pattern), shapes(candidates));
    if group.is_empty() || group.len() != pattern.len() {
        return Vec::new();
    }
    // Text reads the same way in a mirrored copy, but not in a mirrored block.
    let mirrored = options.mirrored && !group.iter().any(|shape| shape.key.starts_with("TEXT") || shape.key.starts_with("MTEXT"));
    let mut by_key: FxHashMap<&str, Vec<usize>> = FxHashMap::default();
    for (index, other) in others.iter().enumerate() {
        by_key.entry(&other.key).or_default().push(index);
    }
    if group.iter().any(|shape| !by_key.contains_key(shape.key.as_str())) {
        return Vec::new();
    }
    let (mut lo, mut hi) = (DVec2::MAX, DVec2::MIN);
    for p in group.iter().flat_map(|shape| &shape.points) {
        (lo, hi) = (lo.min(*p), hi.max(*p));
    }
    let radius = group.iter().flat_map(|shape| &shape.lengths).fold(0.0f64, |a, b| a.max(*b));
    let extent = (hi - lo).length().max(radius);
    let noise = lo.abs().max(hi.abs()).max_element() * 1.0e-12;
    let room = (extent * options.tolerance).max(noise).max(1.0e-12);

    let search = Search { group: &group, others: &others, by_key, mirrored, scaled: options.scaled, extent, room };
    let mut found = search.matches(pattern, search.placements());
    let own: FxHashSet<Handle> = pattern.iter().copied().collect();
    // The group itself first, then as they lie on the page.
    let corner = |found: &Found| found.placement.apply(DVec2::new(lo.x, hi.y));
    found.sort_by(|a, b| {
        let is_own = |found: &Found| !own.contains(&found.handles[0]);
        let (p, q) = (corner(a), corner(b));
        is_own(a).cmp(&is_own(b)).then(q.y.total_cmp(&p.y)).then(p.x.total_cmp(&q.x))
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::{Circle, Line, Text};
    use document::types::Vector3;

    /// A chair: an L of two lines with a circle off its axis, and a text.
    fn chair(document: &mut Document, at: &Placement) -> Vec<Handle> {
        let on = |x: f64, y: f64| {
            let p = at.apply(DVec2::new(x, y));
            Vector3::new(p.x, p.y, 0.0)
        };
        let mut circle = Circle::new();
        (circle.center, circle.radius) = (on(3.0, 1.0), 0.5 * at.size);
        vec![
            document.add_entity(EntityType::Line(Line::from_points(on(0.0, 0.0), on(4.0, 0.0)))).unwrap(),
            document.add_entity(EntityType::Line(Line::from_points(on(0.0, 2.0), on(0.0, 0.0)))).unwrap(),
            document.add_entity(EntityType::Circle(circle)).unwrap(),
        ]
    }

    #[test]
    fn copies_are_found_moved_turned_mirrored_and_scaled() {
        let mut document = Document::new();
        let moved = Placement { origin: DVec2::new(500_000.0, 40.0), ..Placement::HERE };
        let turned = Placement { origin: DVec2::new(30.0, 7.0), angle: 0.7, ..Placement::HERE };
        let mirrored = Placement { origin: DVec2::new(-20.0, 3.0), angle: 2.0, mirrored: true, size: 1.0 };
        let large = Placement { origin: DVec2::new(0.0, 90.0), angle: 1.0, mirrored: false, size: 2.5 };
        let pattern = chair(&mut document, &Placement::HERE);
        let all: Vec<Vec<Handle>> =
            [moved, turned, mirrored, large].iter().map(|at| chair(&mut document, at)).collect();
        // Nearly one: its circle is somewhere else.
        let mut near = chair(&mut document, &Placement { origin: DVec2::new(60.0, 0.0), ..Placement::HERE });
        if let Some(EntityType::Circle(circle)) = document.get_entity_mut(near.pop().unwrap()) {
            circle.center.x += 0.2;
        }
        let _ = document.add_entity(EntityType::Text(Box::new(Text::with_value("x", Vector3::new(1.0, 1.0, 0.0)))));
        let candidates: Vec<Handle> = document.entities().map(|entity| entity.common().handle).collect();
        let find = |options: Options| {
            let mut found = find_copies(&document, &pattern, &candidates, &options);
            assert_eq!(found.remove(0).placement, Placement::HERE, "the group itself");
            for copy in &found {
                let from = document.get_entity(copy.handles[2]).unwrap().as_entity().bounding_box();
                let center = copy.placement.apply(DVec2::new(3.0, 1.0));
                assert!((from.min.x + from.max.x - 2.0 * center.x).abs() < 1.0e-6, "{copy:?}");
            }
            let mut sets: Vec<Vec<Handle>> = found.into_iter().map(|copy| copy.handles).collect();
            sets.sort();
            sets
        };
        assert_eq!(find(Options { scaled: true, ..Default::default() }), all);
        assert_eq!(find(Options::default()), all[..3]);
        assert_eq!(find(Options { mirrored: false, ..Default::default() }), all[..2]);
    }

    /// Placed twice is the placement of both.
    #[test]
    fn placements_follow_each_other() {
        let a = Placement { origin: DVec2::new(1.0, 2.0), angle: 0.4, size: 2.0, mirrored: true };
        let b = Placement { origin: DVec2::new(-3.0, 5.0), angle: 1.1, size: 0.5, mirrored: true };
        let p = DVec2::new(0.7, -0.2);
        assert!(a.after(&b).apply(p).distance(a.apply(b.apply(p))) < 1.0e-12);
    }
}
