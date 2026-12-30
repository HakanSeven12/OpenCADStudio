//! Placing the objects of a block: the document library's transform, with the
//! things it does not know about.
//!
//! - A dimension whose text is placed automatically stores no text point
//!   (zero). Transforming that zero gave it a point, and the text jumped to
//!   where the drawing origin lands.
//! - A hatch boundary stored as a polyline has bulges, which describe circular
//!   arcs only. Under an uneven scale they become elliptical arcs.
//! - An uneven scale moves the axes of an ellipse. The library keeps the old
//!   ones for a hatch boundary, and starts a mirrored arc from the wrong side.
//! - The library sizes the letters and the box of a text, not its columns.
//! - A multileader without a plane, which hangs its text from its landing, got
//!   one.
//! - An underlay kept one scale for both directions, and was never flipped.
//! - Text out of a mirrored reference is mirrored too, or readable in the same
//!   place, as MIRRTEXT says.

use document::entities::hatch::{
    BoundaryEdge, CircularArcEdge, EllipticArcEdge, LineEdge, PolylineEdge,
};
use document::entities::{Dimension, Hatch, Insert, MText};
use document::types::{Matrix3, Transform, Vector2, Vector3};
use document::{Document, EntityType};

use super::letters::Letters;
use super::{capture_text_orient, faces_up, make_readable};
use crate::entities::mtext::carry_columns;
use crate::entities::multileader::Stood;
use crate::entities::polyline::{carrying_height, height_from_vertices, height_to_vertices};
use crate::entities::underlay;

/// Whether the text of `dim` is placed by its style, with no point stored.
pub fn dimension_text_is_automatic(dim: &Dimension) -> bool {
    let base = dim.base();
    !base.text_user_positioned && base.text_middle_point == Vector3::ZERO
}

/// Move `entity` by `transform`, as a block reference places its objects.
pub fn place_entity(entity: &mut EntityType, transform: &Transform) {
    let automatic_text = match entity {
        EntityType::Dimension(dim) => dimension_text_is_automatic(dim),
        EntityType::Hatch(hatch) => {
            split_bulged_boundaries(hatch, transform);
            let sides = elliptic_sides(hatch, transform);
            document::Entity::apply_transform(&mut **hatch, transform);
            return set_elliptic_sides(hatch, &sides);
        }
        EntityType::MText(text) => {
            let (height, columns) = (text.height, text.column_data.clone());
            document::Entity::apply_transform(&mut **text, transform);
            return carry_columns(text, height, &columns);
        }
        EntityType::MultiLeader(leader) => {
            let stood = Stood::of(leader);
            document::Entity::apply_transform(&mut **leader, transform);
            return stood.set_right_after(leader, transform);
        }
        EntityType::Underlay(underlay) => return underlay::place(underlay, transform),
        EntityType::Polyline2D(polyline) => {
            return carrying_height(polyline, |polyline| {
                document::Entity::apply_transform(polyline, transform);
            });
        }
        _ => false,
    };
    entity.as_entity_mut().apply_transform(transform);
    if automatic_text {
        if let EntityType::Dimension(dim) = entity {
            dim.base_mut().text_middle_point = Vector3::ZERO;
        }
    }
}

/// The pieces `insert` explodes into, from the objects of its block already
/// moved to the block's base point.
pub fn explode_insert(
    document: &Document,
    insert: &Insert,
    mut entities: Vec<EntityType>,
) -> Vec<EntityType> {
    let transform = insert.get_transform();
    let mut sides = Vec::new();
    for entity in &mut entities {
        let stored = document.get_entity(entity.common().handle);
        let automatic_text = match stored {
            Some(EntityType::Dimension(stored)) => dimension_text_is_automatic(stored),
            Some(_) => false,
            // Out of a nested block that was opened: its point is as stored.
            None => matches!(&*entity, EntityType::Dimension(dim) if dimension_text_is_automatic(dim)),
        };
        match entity {
            // Not a number stays that through the transform, so the pieces
            // whose text had no point are known afterwards.
            EntityType::Dimension(dim) if automatic_text => {
                dim.base_mut().text_middle_point = Vector3::new(f64::NAN, f64::NAN, f64::NAN);
            }
            EntityType::Hatch(hatch) => {
                split_bulged_boundaries(hatch, &transform);
                sides.push(elliptic_sides(hatch, &transform));
            }
            // The way to the base point of the block gave it a plane.
            EntityType::MultiLeader(leader) => {
                if matches!(stored, Some(EntityType::MultiLeader(stored))
                    if stored.context.base_point == Vector3::ZERO)
                {
                    leader.context.base_point = Vector3::ZERO;
                }
            }
            EntityType::Polyline2D(polyline) => height_to_vertices(polyline),
            _ => {}
        }
    }
    let mut pieces = insert.explode(&entities);
    super::solids::rebuild_stretched(&entities, &mut pieces, &transform);
    // Every copy of the block has its texts, leaders and hatches in the same order.
    let texts = entities.iter().filter_map(|entity| match entity {
        EntityType::MText(text) => Some((text.height, &text.column_data)),
        _ => None,
    });
    let leaders = entities.iter().filter_map(|entity| match entity {
        EntityType::MultiLeader(leader) => Some(Stood::of(leader)),
        _ => None,
    });
    let pages = entities.iter().filter_map(|entity| match entity {
        EntityType::Underlay(page) => {
            let mut page = page.clone();
            underlay::place(&mut page, &transform);
            Some(page)
        }
        _ => None,
    });
    let (mut texts, mut leaders, mut pages) = (texts.cycle(), leaders.cycle(), pages.cycle());
    let mut sides = sides.iter().cycle();
    let mirrored = is_mirror(&transform);
    let letters: Vec<_> = entities
        .iter()
        .filter(|entity| matches!(entity, EntityType::Text(_) | EntityType::AttributeDefinition(_)))
        .map(|entity| Letters::after(entity, &transform))
        .collect();
    let mut letters = letters.iter().cycle();
    let was: Vec<_> = entities
        .iter()
        .filter(|entity| mirrored && !document.header.mirror_text && text_normal(entity).is_some())
        .map(|entity| capture_text_orient(entity, document))
        .collect();
    let mut was = was.iter().cycle();
    for piece in &mut pieces {
        if matches!(piece, EntityType::Text(_) | EntityType::AttributeDefinition(_)) {
            if let Some(Some(letters)) = letters.next() {
                letters.set(piece);
            }
        }
        if let Some(normal) = text_normal(piece).filter(|_| mirrored) {
            match was.next() {
                Some(Some(was)) if faces_up(&normal) => make_readable(piece, was, true),
                _ => mirror_glyphs(piece),
            }
        }
        match piece {
            EntityType::Dimension(dim) if dim.base().text_middle_point.x.is_nan() => {
                dim.base_mut().text_middle_point = Vector3::ZERO;
            }
            EntityType::Hatch(hatch) => {
                if let Some(sides) = sides.next() {
                    set_elliptic_sides(hatch, sides);
                }
            }
            EntityType::MText(text) => {
                if let Some((height, columns)) = texts.next() {
                    carry_columns(text, height, columns);
                }
            }
            EntityType::MultiLeader(leader) => {
                if let Some(stood) = leaders.next() {
                    stood.set_right_after(leader, &transform);
                }
            }
            EntityType::Underlay(page) => {
                if let Some(placed) = pages.next() {
                    page.set_scale_xyz(placed.x_scale, placed.y_scale, placed.z_scale);
                    (page.rotation, page.normal) = (placed.rotation, placed.normal);
                }
            }
            EntityType::Polyline2D(polyline) => height_from_vertices(polyline),
            _ => {}
        }
    }
    pieces
}

/// The normal of a text, whose letters a mirrored block shows the other way.
fn text_normal(entity: &EntityType) -> Option<Vector3> {
    match entity {
        EntityType::Text(text) => Some(text.normal),
        EntityType::MText(text) => Some(text.normal),
        EntityType::AttributeDefinition(tag) => Some(tag.normal),
        _ => None,
    }
}

/// Whether `transform` turns a right hand into a left one.
fn is_mirror(transform: &Transform) -> bool {
    let [x, y, z] = [Vector3::UNIT_X, Vector3::UNIT_Y, Vector3::UNIT_Z]
        .map(|axis| transform.apply_rotation(axis));
    x.cross(&y).dot(&z) < 0.0
}

/// The library's transform gives a mirrored text its new place and direction,
/// and leaves its letters as they were. They stay as the block shows them.
fn mirror_glyphs(piece: &mut EntityType) {
    match piece {
        EntityType::Text(text) => {
            mirror_letters(&mut text.rotation, &mut text.generation_flags, None);
        }
        EntityType::AttributeDefinition(tag) => {
            let paragraph = tag.embedded_mtext.as_deref_mut();
            mirror_letters(&mut tag.rotation, &mut tag.text_generation_flags, paragraph);
        }
        // No flag for it: the normal says which side of the text is seen.
        EntityType::MText(text) => text.normal = -text.normal,
        _ => {}
    }
}

/// The same for a line of text with this angle and these flags (group 71), or for the
/// paragraph an attribute of several lines shows.
pub fn mirror_letters(rotation: &mut f64, flags: &mut i16, paragraph: Option<&mut MText>) {
    *rotation = (*rotation + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU);
    *flags ^= 2;
    if let Some(text) = paragraph {
        text.normal = -text.normal;
    }
}

/// The arcs in the boundary of `hatch` as `transform` places them, one entry for each
/// edge, except that their centres are not moved. The two axes of an ellipse go to
/// two directions that still describe the ellipse but are seldom its axes, and the
/// parameter starts from the new ones.
fn elliptic_sides(hatch: &Hatch, transform: &Transform) -> Vec<Option<EllipticArcEdge>> {
    let plane = Matrix3::arbitrary_axis(hatch.normal);
    let to_new = Matrix3::arbitrary_axis(transform.apply_rotation(hatch.normal).normalize())
        .transpose();
    let moved = |x: f64, y: f64| {
        let v = to_new * transform.apply_rotation(plane * Vector3::new(x, y, 0.0));
        Vector2::new(v.x, v.y)
    };
    let side = |edge: &BoundaryEdge| {
        let (mut side, major, ratio) = match edge {
            BoundaryEdge::EllipticArc(arc) => {
                (arc.clone(), arc.major_axis_endpoint, arc.minor_axis_ratio)
            }
            BoundaryEdge::CircularArc(arc) => {
                let major = Vector2::new(arc.radius, 0.0);
                let side = EllipticArcEdge {
                    center: arc.center,
                    major_axis_endpoint: major,
                    minor_axis_ratio: 1.0,
                    start_angle: arc.start_angle,
                    end_angle: arc.end_angle,
                    counter_clockwise: arc.counter_clockwise,
                };
                (side, major, 1.0)
            }
            _ => return None,
        };
        let (p, q) = (moved(major.x, major.y), moved(-major.y * ratio, major.x * ratio));
        let turn = 0.5
            * (2.0 * (p.x * q.x + p.y * q.y))
                .atan2(p.x * p.x + p.y * p.y - q.x * q.x - q.y * q.y);
        let (sin, cos) = turn.sin_cos();
        let long = Vector2::new(p.x * cos + q.x * sin, p.y * cos + q.y * sin);
        let short = Vector2::new(q.x * cos - p.x * sin, q.y * cos - p.y * sin);
        let length = long.x.hypot(long.y);
        if length <= 0.0 || !length.is_finite() {
            return None;
        }
        side.major_axis_endpoint = long;
        side.minor_axis_ratio = short.x.hypot(short.y) / length;
        // A clockwise edge stores its angles mirrored. A mirror turns the parameter
        // and that direction around, which leaves the stored angle as it is.
        let turn = if side.counter_clockwise { turn } else { -turn };
        let sweep = side.end_angle - side.start_angle;
        side.start_angle = (side.start_angle - turn).rem_euclid(std::f64::consts::TAU);
        side.end_angle = side.start_angle + sweep;
        side.counter_clockwise ^= p.x * q.y - p.y * q.x < 0.0;
        Some(side)
    };
    hatch.paths.iter().flat_map(|path| &path.edges).map(side).collect()
}

/// Give the elliptical arcs of `hatch`, moved by the library, the axes and angles in
/// `sides`. An arc that stayed round is right as it is.
fn set_elliptic_sides(hatch: &mut Hatch, sides: &[Option<EllipticArcEdge>]) {
    let edges = hatch.paths.iter_mut().flat_map(|path| &mut path.edges);
    for (edge, side) in edges.zip(sides) {
        if let (BoundaryEdge::EllipticArc(edge), Some(side)) = (edge, side) {
            *edge = EllipticArcEdge { center: edge.center, ..side.clone() };
        }
    }
}

/// Replace the bulged polylines in the boundary of `hatch` with lines and arcs
/// when `transform` would not keep a circle in its plane round. Other
/// boundaries and transforms are left as they are.
pub fn split_bulged_boundaries(hatch: &mut Hatch, transform: &Transform) {
    let plane = Matrix3::arbitrary_axis(hatch.normal);
    let x = transform.apply_rotation(plane * Vector3::UNIT_X);
    let y = transform.apply_rotation(plane * Vector3::UNIT_Y);
    let (lx, ly) = (x.length(), y.length());
    let size = lx.max(ly);
    if (lx - ly).abs() <= 1e-10 * size && x.dot(&y).abs() <= 1e-10 * size * size {
        return;
    }
    for path in &mut hatch.paths {
        let bulged = |edge: &BoundaryEdge| {
            matches!(edge, BoundaryEdge::Polyline(p) if p.vertices.iter().any(|v| v.z.abs() > 1e-10))
        };
        if !path.edges.iter().any(bulged) {
            continue;
        }
        path.edges = std::mem::take(&mut path.edges)
            .into_iter()
            .flat_map(|edge| match edge {
                BoundaryEdge::Polyline(polyline) => polyline_edges(&polyline),
                edge => vec![edge],
            })
            .collect();
        path.flags.set_polyline(false);
    }
}

/// The sides of a boundary polyline as separate lines and arcs. A boundary is
/// always closed, whether or not the polyline says so.
fn polyline_edges(polyline: &PolylineEdge) -> Vec<BoundaryEdge> {
    let count = polyline.vertices.len();
    let mut edges = Vec::with_capacity(count);
    for (index, from) in polyline.vertices.iter().enumerate() {
        let to = polyline.vertices[(index + 1) % count];
        let (start, end) = (Vector2::new(from.x, from.y), Vector2::new(to.x, to.y));
        let (dx, dy) = (end.x - start.x, end.y - start.y);
        if dx.hypot(dy) <= 1e-12 {
            continue;
        }
        let last = index + 1 == count;
        let bulge = if last && !polyline.is_closed { 0.0 } else { from.z };
        if bulge.abs() <= 1e-10 {
            edges.push(BoundaryEdge::Line(LineEdge { start, end }));
            continue;
        }
        // The centre stands off the middle of the chord, on its left for a
        // counterclockwise arc of less than half a turn.
        let off = (1.0 - bulge * bulge) / (4.0 * bulge);
        let center = Vector2::new(
            (start.x + end.x) * 0.5 - dy * off,
            (start.y + end.y) * 0.5 + dx * off,
        );
        let radius = (start.x - center.x).hypot(start.y - center.y);
        let from_angle = (start.y - center.y).atan2(start.x - center.x);
        let counter_clockwise = bulge > 0.0;
        // A clockwise edge stores its angles mirrored, still increasing.
        let start_angle = if counter_clockwise { from_angle } else { -from_angle }
            .rem_euclid(std::f64::consts::TAU);
        edges.push(BoundaryEdge::CircularArc(CircularArcEdge {
            center,
            radius,
            start_angle,
            end_angle: start_angle + 4.0 * bulge.abs().atan(),
            counter_clockwise,
        }));
    }
    edges
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::hatch::BoundaryPath;
    use document::entities::DimensionLinear;

    fn bulged_hatch(sign: f64) -> Hatch {
        // A 40 x 30 box whose right side is a half circle.
        let mut corners = vec![
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(40.0, 0.0, 1.0),
            Vector3::new(40.0, 30.0, 0.0),
            Vector3::new(0.0, 30.0, 0.0),
        ];
        if sign < 0.0 {
            corners = vec![
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(0.0, 30.0, 0.0),
                Vector3::new(40.0, 30.0, -1.0),
                Vector3::new(40.0, 0.0, 0.0),
            ];
        }
        let mut path = BoundaryPath::external();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge {
            vertices: corners,
            is_closed: true,
        }));
        let mut hatch = Hatch::new();
        hatch.paths = vec![path];
        hatch
    }

    /// Points along the boundary, each arc in the direction it is drawn.
    fn ends(edge: &BoundaryEdge) -> [Vector2; 3] {
        match edge {
            BoundaryEdge::Line(l) => {
                let middle =
                    Vector2::new((l.start.x + l.end.x) * 0.5, (l.start.y + l.end.y) * 0.5);
                [l.start, middle, l.end]
            }
            BoundaryEdge::EllipticArc(e) => {
                let at = |stored: f64| {
                    let t = if e.counter_clockwise { stored } else { -stored };
                    let major = e.major_axis_endpoint;
                    let minor = Vector2::new(-major.y, major.x);
                    Vector2::new(
                        e.center.x + major.x * t.cos() + minor.x * e.minor_axis_ratio * t.sin(),
                        e.center.y + major.y * t.cos() + minor.y * e.minor_axis_ratio * t.sin(),
                    )
                };
                [
                    at(e.start_angle),
                    at((e.start_angle + e.end_angle) * 0.5),
                    at(e.end_angle),
                ]
            }
            other => panic!("unexpected edge {other:?}"),
        }
    }

    #[test]
    fn an_uneven_scale_stretches_the_arcs_of_a_hatch_boundary() {
        let quarter = Transform::from_rotation(Vector3::UNIT_Z, 0.5);
        for (sx, sy) in [(1.0, 0.5), (0.5, 1.0), (-1.0, 0.5), (2.0, -1.0)] {
            for sign in [1.0, -1.0] {
                for turn in [None, Some(&quarter)] {
                    let mut transform = Transform::from_scaling(Vector3::new(sx, sy, 1.0));
                    if let Some(turn) = turn {
                        transform = transform.then(turn);
                    }
                    let mut placed = EntityType::Hatch(Box::new(bulged_hatch(sign)));
                    place_entity(&mut placed, &transform);
                    let EntityType::Hatch(hatch) = placed else {
                        unreachable!()
                    };
                    let path = &hatch.paths[0];
                    assert!(!path.is_polyline());
                    let sides: Vec<_> = path.edges.iter().map(ends).collect();
                    assert_eq!(sides.len(), 4);
                    for (index, side) in sides.iter().enumerate() {
                        let next = sides[(index + 1) % 4][0];
                        assert!(
                            (side[2].x - next.x).hypot(side[2].y - next.y) < 1e-9,
                            "{sx} {sy} {sign}: gap after side {index}"
                        );
                    }
                    let top = transform.apply(Vector3::new(55.0, 15.0, 0.0));
                    assert!(
                        sides
                            .iter()
                            .any(|s| (s[1].x - top.x).hypot(s[1].y - top.y) < 1e-9),
                        "{sx} {sy} {sign}: the arc misses {top:?}: {sides:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn an_even_scale_keeps_the_boundary_polyline() {
        let mut placed = EntityType::Hatch(Box::new(bulged_hatch(1.0)));
        place_entity(&mut placed, &Transform::from_scale(3.0));
        let EntityType::Hatch(hatch) = placed else {
            unreachable!()
        };
        assert!(hatch.paths[0].is_polyline());
    }

    #[test]
    fn automatic_dimension_text_stays_automatic() {
        let shift = Transform::from_translation(Vector3::new(200.0, 0.0, 0.0));
        let mut dimension = DimensionLinear::new(
            Vector3::ZERO,
            Vector3::new(40.0, 0.0, 0.0),
        );
        let mut placed = EntityType::Dimension(Box::new(Dimension::Linear(dimension.clone())));
        place_entity(&mut placed, &shift);
        let EntityType::Dimension(moved) = &placed else {
            unreachable!()
        };
        assert!(dimension_text_is_automatic(moved));

        // A point the user chose moves along.
        dimension.base.text_middle_point = Vector3::new(5.0, 6.0, 0.0);
        dimension.base.text_user_positioned = true;
        let mut placed = EntityType::Dimension(Box::new(Dimension::Linear(dimension)));
        place_entity(&mut placed, &shift);
        let EntityType::Dimension(moved) = &placed else {
            unreachable!()
        };
        assert_eq!(moved.base().text_middle_point, Vector3::new(205.0, 6.0, 0.0));
    }

    /// Half ellipses of both directions, mirrored with an even and an uneven
    /// scale: the ends and the middle land where the points themselves do.
    #[test]
    fn a_mirrored_elliptic_side_keeps_its_ends() {
        for (sx, sy) in [(-1.0, 1.0), (1.0, -1.0), (-0.2, 1.0), (1.0, -5.0)] {
            for counter_clockwise in [true, false] {
                let edge = BoundaryEdge::EllipticArc(EllipticArcEdge {
                    center: Vector2::new(7.0, 3.0),
                    major_axis_endpoint: Vector2::new(10.0, 0.0),
                    minor_axis_ratio: 0.5,
                    start_angle: 0.4,
                    end_angle: 2.4,
                    counter_clockwise,
                });
                let transform = Transform::from_scaling(Vector3::new(sx, sy, 1.0));
                let want = ends(&edge).map(|p| transform.apply(Vector3::new(p.x, p.y, 0.0)));
                let mut path = BoundaryPath::external();
                path.add_edge(edge);
                let mut hatch = Hatch::new();
                hatch.paths = vec![path];
                let mut placed = EntityType::Hatch(Box::new(hatch));
                place_entity(&mut placed, &transform);
                let EntityType::Hatch(hatch) = placed else {
                    unreachable!()
                };
                for (got, want) in ends(&hatch.paths[0].edges[0]).iter().zip(want) {
                    assert!(
                        (got.x - want.x).hypot(got.y - want.y) < 1e-9,
                        "{sx} {sy} {counter_clockwise}: {got:?}, want {want:?}"
                    );
                }
            }
        }
    }

    /// The same for an ellipse at an angle to the scale, whose axes do not stay square,
    /// and for a circle that the way there skews. Placed on its own and out of a block
    /// repeated along a row.
    #[test]
    fn an_uneven_scale_finds_the_new_axes_of_an_elliptic_side() {
        let slanted = |counter_clockwise| {
            BoundaryEdge::EllipticArc(EllipticArcEdge {
                center: Vector2::new(5.0, 5.0),
                major_axis_endpoint: Vector2::new(6.0, 2.0),
                minor_axis_ratio: 0.5,
                start_angle: 0.4,
                end_angle: 2.4,
                counter_clockwise,
            })
        };
        let hatch_of = |edge: BoundaryEdge| {
            let mut path = BoundaryPath::external();
            path.add_edge(edge);
            let mut hatch = Hatch::new();
            hatch.paths = vec![path];
            EntityType::Hatch(Box::new(hatch))
        };
        let check = |placed: &EntityType, want: [Vector3; 3], case: &str| {
            let EntityType::Hatch(hatch) = placed else {
                unreachable!()
            };
            for (got, want) in ends(&hatch.paths[0].edges[0]).iter().zip(want) {
                assert!(
                    (got.x - want.x).hypot(got.y - want.y) < 1e-9,
                    "{case}: {got:?}, want {want:?}"
                );
            }
        };
        for (sx, sy) in [(2.0, 1.0), (-2.0, 1.0), (1.0, 3.0), (0.25, -1.0)] {
            for counter_clockwise in [true, false] {
                let case = format!("{sx} {sy} {counter_clockwise}");
                let edge = slanted(counter_clockwise);
                let on = |t: &Transform| ends(&edge).map(|p| t.apply(Vector3::new(p.x, p.y, 0.0)));
                let scale = Transform::from_scaling(Vector3::new(sx, sy, 1.0));
                let mut placed = hatch_of(edge.clone());
                place_entity(&mut placed, &scale);
                check(&placed, on(&scale), &case);

                let mut insert = Insert::new("FILL", Vector3::new(1.0, 2.0, 0.0));
                insert.set_x_scale(sx);
                insert.set_y_scale(sy);
                insert.column_count = 2;
                insert.column_spacing = 50.0;
                let pieces = explode_insert(&Document::new(), &insert, vec![hatch_of(edge.clone())]);
                assert_eq!(pieces.len(), 2);
                for (piece, along) in pieces.iter().zip([0.0, 50.0]) {
                    let step = Transform::from_translation(Vector3::new(along, 0.0, 0.0));
                    check(piece, on(&insert.get_transform().then(&step)), &case);
                }

                let round = BoundaryEdge::CircularArc(CircularArcEdge {
                    center: Vector2::new(5.0, 5.0),
                    radius: 4.0,
                    start_angle: 0.4,
                    end_angle: 2.4,
                    counter_clockwise,
                });
                let skew = Transform::from_rotation(Vector3::UNIT_Z, 0.5).then(&scale);
                let want = [0.4, 1.4, 2.4].map(|a: f64| {
                    let a = if counter_clockwise { a } else { -a };
                    skew.apply(Vector3::new(5.0 + 4.0 * a.cos(), 5.0 + 4.0 * a.sin(), 0.0))
                });
                let mut placed = hatch_of(round);
                place_entity(&mut placed, &skew);
                check(&placed, want, &case);
            }
        }
    }

    #[test]
    fn a_text_out_of_a_scaled_block_has_columns_of_its_size() {
        let mut text = document::entities::MText::with_value("A", Vector3::ZERO);
        text.height = 1.0;
        text.column_data.column_type = 2;
        text.column_data.column_count = 2;
        text.column_data.width = 10.0;
        text.column_data.gutter = 2.0;
        text.column_data.heights = vec![4.0, 0.0];
        let mut plain = text.clone();
        plain.height = 5.0;
        plain.column_data.width = 7.0;
        let block = [text, plain].map(|text| EntityType::MText(Box::new(text)));
        let mut insert = Insert::new("NOTES", Vector3::ZERO);
        insert.set_x_scale(3.0);
        insert.set_y_scale(3.0);
        insert.set_z_scale(3.0);
        insert.column_count = 2;
        let of = |entity: &EntityType| match entity {
            EntityType::MText(text) => {
                let c = &text.column_data;
                (text.height, c.width, c.gutter, c.heights[0])
            }
            _ => unreachable!("the block holds texts"),
        };
        let pieces = explode_insert(&Document::new(), &insert, block.to_vec());
        let pieces: Vec<_> = pieces.iter().map(of).collect();
        let once = [(3.0, 30.0, 6.0, 12.0), (15.0, 21.0, 6.0, 12.0)];
        assert_eq!(pieces, [once, once].concat());

        let mut member = block[0].clone();
        place_entity(&mut member, &Transform::from_scale(0.5));
        assert_eq!(of(&member), (0.5, 5.0, 1.0, 2.0));
    }

    /// Where the points of the letters of a text land in the drawing.
    fn letters(entity: &EntityType, document: &Document) -> Vec<Vector3> {
        use crate::display::render_entity::RenderObject;
        use crate::entities::traits::RenderConvertible;
        let drawn = match entity {
            EntityType::Text(text) => text.to_render(document),
            EntityType::MText(text) => text.to_render(document),
            other => panic!("{other:?}"),
        };
        let RenderObject::Text(runs) = drawn.unwrap().object else {
            panic!("a text renders as text")
        };
        runs.iter()
            .flat_map(|run| {
                let (strokes, fill_tris) = run.outlines();
                strokes.iter().flatten().chain(&fill_tris).map(|&[x, y]| {
                    let (x, y) = (f64::from(x), f64::from(y));
                    match &run.plane {
                        Some(plane) => {
                            let [x, y, z] = [0, 1, 2].map(|k| {
                                plane.origin[k] + plane.x_axis[k] * x + plane.y_axis[k] * y
                            });
                            Vector3::new(x, y, z)
                        }
                        None => Vector3::new(run.origin[0] + x, run.origin[1] + y, 0.0),
                    }
                })
                .collect::<Vec<_>>()
            })
            .collect()
    }

    fn assert_close(got: &[Vector3], want: &[Vector3], what: &str) {
        assert_eq!(got.len(), want.len(), "{what}");
        assert!(got.len() > 10, "{what}: nothing drawn");
        for (got, want) in got.iter().zip(want) {
            assert!((*got - *want).length() < 1e-3, "{what}: {got:?}, want {want:?}");
        }
    }

    /// With MIRRTEXT on the letters of an exploded text lie where the block
    /// showed them, in a mirrored reference too. A paragraph text explodes once
    /// more.
    #[test]
    fn text_of_a_mirrored_block_stays_mirrored() {
        use document::entities::{MText, Text};
        let mut document = Document::new();
        document.header.mirror_text = true;
        let mut line = Text::with_value("Lamp F", Vector3::new(3.0, 2.0, 0.0));
        (line.height, line.rotation) = (2.5, 0.3);
        let mut lines = MText::with_value("Lamp F\\PRow 7", Vector3::new(4.0, 9.0, 0.0));
        (lines.height, lines.rotation) = (2.5, 0.3);
        let texts = [EntityType::Text(Box::new(line)), EntityType::MText(Box::new(lines))];
        for (sx, sy, turn) in [(1.0, 1.0, 0.5), (-1.0, 1.0, 0.0), (1.0, -1.0, 0.0), (-2.0, 2.0, 0.5)] {
            let mut insert = Insert::new("LAMP", Vector3::new(20.0, 5.0, 0.0));
            insert.set_x_scale(sx);
            insert.set_y_scale(sy);
            insert.set_z_scale(sx.abs());
            insert.rotation = turn;
            let transform = insert.get_transform();
            let pieces = explode_insert(&document, &insert, texts.to_vec());
            assert_eq!(pieces.len(), 2);
            for (piece, text) in pieces.iter().zip(&texts) {
                let want: Vec<_> =
                    letters(text, &document).into_iter().map(|p| transform.apply(p)).collect();
                let what = format!("{sx} {sy} {turn} {}", piece.as_entity().entity_type());
                assert_close(&letters(piece, &document), &want, &what);
                if let EntityType::MText(text) = piece {
                    let again: Vec<_> = crate::entities::mtext::explode_mtext(text, &document)
                        .iter()
                        .flat_map(|line| letters(line, &document))
                        .collect();
                    assert_close(&again, &want, &format!("{what}, exploded again"));
                }
            }
        }
    }

    /// A line of text out of a stretched block takes the height, the width factor
    /// and the slant it is shown with.
    #[test]
    fn text_of_a_stretched_block_keeps_the_letters_it_shows() {
        use document::entities::Text;
        let mut document = Document::new();
        document.header.mirror_text = true;
        let mut level = Text::with_value("Lamp F", Vector3::new(3.0, 2.0, 0.0));
        (level.height, level.width_factor) = (2.5, 0.8);
        let mut turned = level.clone();
        (turned.rotation, turned.oblique_angle) = (0.4, 0.2);
        let mut backward = turned.clone();
        backward.generation_flags = 2;
        let texts = [level, turned, backward].map(|text| EntityType::Text(Box::new(text)));
        for (sx, sy, turn) in [(1.0, 2.0, 0.0), (3.0, 1.0, 0.5), (-2.0, 3.0, 0.5), (2.0, -1.0, 0.0)] {
            let mut insert = Insert::new("LAMP", Vector3::new(20.0, 5.0, 0.0));
            insert.set_x_scale(sx);
            insert.set_y_scale(sy);
            insert.rotation = turn;
            let transform = insert.get_transform();
            let pieces = explode_insert(&document, &insert, texts.to_vec());
            assert_eq!(pieces.len(), texts.len());
            for (at, (piece, text)) in pieces.iter().zip(&texts).enumerate() {
                let want: Vec<_> =
                    letters(text, &document).into_iter().map(|p| transform.apply(p)).collect();
                assert_close(&letters(piece, &document), &want, &format!("{sx} {sy} {turn} text {at}"));
            }
            if (sx, sy, turn) == (1.0, 2.0, 0.0) {
                let EntityType::Text(level) = &pieces[0] else {
                    panic!("{pieces:?}");
                };
                assert!((level.height - 5.0).abs() < 1e-9 && (level.width_factor - 0.4).abs() < 1e-9);
            }
        }
    }

    /// The left, bottom, right and top of the letters of a text, along it.
    fn box_along(entity: &EntityType, document: &Document, angle: f64) -> [f64; 4] {
        let (sin, cos) = angle.sin_cos();
        let empty = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        letters(entity, document).iter().fold(empty, |b, p| {
            let (x, y) = (p.x * cos + p.y * sin, p.y * cos - p.x * sin);
            [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)]
        })
    }

    /// With MIRRTEXT off, as in a new drawing, the text of a mirrored block is
    /// one to read, in the box where the block showed it (measured).
    #[test]
    fn text_of_a_mirrored_block_can_be_read() {
        use document::entities::mtext::AttachmentPoint as AP;
        use document::entities::{MText, Text};
        let document = Document::new();
        let mut line = Text::with_value("Lamp F", Vector3::new(3.0, 2.0, 0.0));
        (line.height, line.rotation) = (2.5, 0.3);
        let mut centred = line.clone();
        centred.horizontal_alignment = document::entities::TextHorizontalAlignment::Center;
        centred.alignment_point = Some(Vector3::new(8.0, 2.0, 0.0));
        let mut lines = MText::with_value("Lamp F\\PRow 7", Vector3::new(4.0, 9.0, 0.0));
        (lines.height, lines.rotation) = (2.5, 0.3);
        let texts = [
            EntityType::Text(Box::new(line)),
            EntityType::Text(Box::new(centred)),
            EntityType::MText(Box::new(lines)),
        ];
        for (sx, sy, turn, angle, at, corner) in [
            (-1.0, 1.0, 0.0, -0.3, (16.0, 14.0), AP::TopRight),
            (1.0, -1.0, 0.0, -0.3, (24.0, -4.0), AP::BottomLeft),
            (-2.0, 2.0, 0.5, 0.2, (4.34968, 16.96108), AP::TopRight),
        ] {
            let mut insert = Insert::new("LAMP", Vector3::new(20.0, 5.0, 0.0));
            insert.set_x_scale(sx);
            insert.set_y_scale(sy);
            insert.set_z_scale(f64::abs(sx));
            insert.rotation = turn;
            let transform = insert.get_transform();
            let pieces = explode_insert(&document, &insert, texts.to_vec());
            for (piece, text) in pieces.iter().zip(&texts) {
                let what = format!("{sx} {sy} {turn} {}", piece.as_entity().entity_type());
                let (rotation, normal) = match piece {
                    EntityType::Text(text) => {
                        assert_eq!(text.generation_flags, 0, "{what}");
                        (text.rotation, text.normal)
                    }
                    EntityType::MText(text) => {
                        let off = (text.insertion_point.x - at.0).hypot(text.insertion_point.y - at.1);
                        assert!(off < 1e-4, "{what}: {:?}", text.insertion_point);
                        assert_eq!(text.attachment_point, corner, "{what}");
                        (text.rotation, text.normal)
                    }
                    other => panic!("{other:?}"),
                };
                assert_eq!(normal, Vector3::UNIT_Z, "{what}");
                assert!((rotation - angle).sin().abs() < 1e-9 && (rotation - angle).cos() > 0.0, "{what}: {rotation}");
                // The box of the letters, not the letters, is the one of the block.
                let got = box_along(piece, &document, angle);
                let (sin, cos) = angle.sin_cos();
                let shown = letters(text, &document).into_iter().map(|p| transform.apply(p));
                let want = shown.fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| {
                    let (x, y) = (p.x * cos + p.y * sin, p.y * cos - p.x * sin);
                    [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)]
                });
                let height = 2.5 * f64::abs(sx);
                if matches!(piece, EntityType::Text(_)) {
                    for (got, want) in got.iter().zip(want) {
                        assert!((got - want).abs() < 0.02 * height, "{what}: {got}, want {want}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_heavy_polyline_out_of_a_raised_block_keeps_its_height() {
        use document::entities::{Polyline2D, Vertex2D};
        let mut polyline = Polyline2D::new();
        polyline.elevation = 3.0;
        for (x, y) in [(0.0, 0.0), (10.0, 0.0), (10.0, 6.0)] {
            polyline.vertices.push(Vertex2D::new(Vector3::new(x, y, 0.0)));
        }
        let entity = EntityType::Polyline2D(Box::new(polyline));
        let mut insert = Insert::new("B", Vector3::new(20.0, 10.0, 4.0));
        insert.set_z_scale(2.0);
        let pieces = explode_insert(&Document::new(), &insert, vec![entity.clone()]);
        let mut placed = entity;
        place_entity(&mut placed, &insert.get_transform());
        for piece in pieces.iter().chain([&placed]) {
            match piece {
                EntityType::Polyline2D(polyline) => assert_eq!(polyline.elevation, 10.0),
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn a_page_in_a_mirrored_uneven_block_is_placed_and_exploded_as_shown() {
        let mut page = document::entities::Underlay::pdf();
        page.insertion_point = Vector3::new(1.0, 2.0, 0.0);
        (page.x_scale, page.y_scale) = (2.0, 2.0);
        let entity = EntityType::Underlay(Box::new(page.clone()));
        let mut insert = Insert::new("B", Vector3::new(20.0, 10.0, 0.0));
        insert.set_x_scale(-2.0);
        insert.set_y_scale(3.0);
        // A flip, and the page turned over: both show it from behind.
        for z_scale in [1.0, -1.0] {
            insert.set_z_scale(z_scale);
            let transform = insert.get_transform();
            let mut placed = entity.clone();
            place_entity(&mut placed, &transform);
            let pieces = explode_insert(&Document::new(), &insert, vec![entity.clone()]);
            assert_eq!(pieces.len(), 1);
            for piece in pieces.iter().chain([&placed]) {
                let EntityType::Underlay(piece) = piece else {
                    panic!("{piece:?}");
                };
                for corner in [[0.0, 0.0], [8.0, 0.0], [5.0, 6.0]] {
                    let [x, y, z] = underlay::local_to_world(&page, corner);
                    let shown = transform.apply(Vector3::new(x, y, z));
                    let [x, y, z] = underlay::local_to_world(piece, corner);
                    assert!((Vector3::new(x, y, z) - shown).length() < 1e-9, "{piece:?}");
                }
            }
        }
    }
}
