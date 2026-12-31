//! Pipe networks: pipes, structures and pressure parts.

use super::*;

/// Millimetres in one unit a part definition field names.
fn part_unit_mm(unit: &str) -> Option<f64> {
    Some(match unit.trim().to_ascii_lowercase().as_str() {
        "mm" => 1.0,
        "cm" => 10.0,
        "m" => 1000.0,
        "inch" | "in" => 25.4,
        "ft" | "foot" | "feet" => 304.8,
        _ => return None,
    })
}

/// Number fields of the part definition among `handles`, by context name,
/// in drawing units where the field has a unit.
pub(super) fn part_size(document: &document::Document, handles: &[u64]) -> std::collections::HashMap<String, f64> {
    let drawing_mm = crate::entities::units::insunits_to_mm(document.header.insertion_units);
    handles
        .iter()
        .filter_map(|h| object_arch(document, *h))
        .find(|o| o.dxf_name == "AECC_NETWORK_PART_DEF")
        .map(|part| {
            part.network_part_fields()
                .into_iter()
                .map(|f| {
                    let value = match (part_unit_mm(&f.unit), drawing_mm) {
                        (Some(unit), Some(drawing)) => f.value * unit / drawing,
                        (None, _) if f.unit.is_empty() => f.value,
                        // ponytail: a unitless drawing keeps the part's own
                        // numbers; set INSUNITS to scale them.
                        _ => f.value,
                    };
                    (f.context, value)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Where a structure stands in plan, for cutting the pipes that enter it.
#[derive(Clone, Copy)]
pub(super) enum Footprint {
    /// A cylinder: insertion point and half its bounding diameter.
    Circle(Vector2, f64),
    /// Any other part: the extents its cached preview records.
    // ponytail: extents are axis-aligned, so a rotated box structure cuts
    // its pipes short of its walls; decode the part's rotation to fit them.
    Box(Vector2, Vector2),
}

impl Footprint {
    pub(super) fn contains(&self, p: Vector2) -> bool {
        match *self {
            Footprint::Circle(c, r) => p.distance(&c) < r - 1e-9,
            Footprint::Box(lo, hi) => p.x > lo.x + 1e-9 && p.x < hi.x - 1e-9 && p.y > lo.y + 1e-9 && p.y < hi.y - 1e-9,
        }
    }

    /// Parameters along `a + t d` where the segment is inside, if any.
    fn inside(&self, a: Vector2, d: Vector2) -> Option<(f64, f64)> {
        match *self {
            Footprint::Circle(c, r) => {
                let len2 = d.x * d.x + d.y * d.y;
                let f = a - c;
                let bq = f.x * d.x + f.y * d.y;
                let disc = bq * bq - len2 * (f.x * f.x + f.y * f.y - r * r);
                (disc > 0.0).then(|| ((-bq - disc.sqrt()) / len2, (-bq + disc.sqrt()) / len2))
            }
            Footprint::Box(lo, hi) => {
                let (mut t0, mut t1) = (f64::NEG_INFINITY, f64::INFINITY);
                for (p, dv, l, h) in [(a.x, d.x, lo.x, hi.x), (a.y, d.y, lo.y, hi.y)] {
                    if dv.abs() < 1e-15 {
                        if p <= l || p >= h {
                            return None;
                        }
                    } else {
                        let (u, v) = ((l - p) / dv, (h - p) / dv);
                        t0 = t0.max(u.min(v));
                        t1 = t1.min(u.max(v));
                    }
                }
                (t1 > t0).then_some((t0, t1))
            }
        }
    }
}

/// The outline of a structure's barrel in plan, closed.
fn structure_outline(data: &ToolsetEntity, document: &document::Document) -> Option<Vec<[f64; 3]>> {
    let [ring, _] = model::structure_stages(data, document)?.pop()?;
    let ring = ring.into_iter().next()?;
    Some(ring.iter().chain(ring.first()).map(|p| [p.x, p.y, 0.0]).collect())
}

fn structure_footprint(document: &document::Document, handle: u64) -> Option<Footprint> {
    let EntityType::Extended(entity) = document.get_entity(Handle::new(handle))? else {
        return None;
    };
    let ExtendedEntityData::Civil(data) = &entity.data else {
        return None;
    };
    let size = part_size(document, &data.decode().handles);
    match size.get("StructDiameter") {
        Some(&diameter) if diameter > 0.0 => {
            let at = data.structure_position()?;
            Some(Footprint::Circle(Vector2::new(at.x, at.y), diameter / 2.0))
        }
        _ => {
            let mut lo = Vector2::new(f64::INFINITY, f64::INFINITY);
            let mut hi = Vector2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
            let outline = if data.profiles.is_empty() { structure_outline(data, document) } else { None };
            let cached = data.profiles.iter().flatten().map(|p| [p.x, p.y]);
            for [x, y] in cached.chain(outline.iter().flatten().map(|p| [p[0], p[1]])) {
                lo = Vector2::new(lo.x.min(x), lo.y.min(y));
                hi = Vector2::new(hi.x.max(x), hi.y.max(y));
            }
            (lo.x < hi.x && lo.y < hi.y).then_some(Footprint::Box(lo, hi))
        }
    }
}

/// Structures a pipe connects to: each of its connectors points at the
/// structure's connector, which points at the structure. A connector's
/// handles end with its partner and its owner (after one null in Civil 3D
/// 2013 drawings, two from 2018).
fn pipe_structures(document: &document::Document, handles: &[u64]) -> Vec<Footprint> {
    let connector = |h: u64| {
        let EntityType::Extended(entity) = document.get_entity(Handle::new(h))? else {
            return None;
        };
        let ExtendedEntityData::Civil(data) = &entity.data else {
            return None;
        };
        (data.dxf_name == "AECC_NETWORK_PART_CONNECTOR").then(|| data.decode().handles)
    };
    handles
        .iter()
        .filter_map(|h| connector(*h))
        .filter_map(|own| {
            let partner = *own.get(own.len().checked_sub(2)?)?;
            (partner != 0).then_some(())?;
            connector(partner)?.last().copied()
        })
        .filter_map(|structure| structure_footprint(document, structure))
        .collect()
}

/// Parts of the segment `a`-`b` outside every footprint.
pub(super) fn outside_footprints(a: Vector2, b: Vector2, footprints: &[Footprint]) -> Vec<(Vector2, Vector2)> {
    let d = b - a;
    if d.x * d.x + d.y * d.y <= 0.0 {
        return Vec::new();
    }
    let mut keep = vec![(0.0f64, 1.0f64)];
    for footprint in footprints {
        let Some((t0, t1)) = footprint.inside(a, d) else {
            continue;
        };
        keep = keep
            .into_iter()
            .flat_map(|(s, e)| {
                let mut parts = Vec::new();
                if t0 > s {
                    parts.push((s, t0.min(e)));
                }
                if t1 < e {
                    parts.push((t1.max(s), e));
                }
                parts.into_iter().filter(|(s, e)| e - s > 1e-9)
            })
            .collect();
    }
    keep.into_iter().map(|(s, e)| (a + d * s, a + d * e)).collect()
}

/// Pipe style components in plan, in the order the style class lists them.
pub(super) const PIPE_CENTERLINE: usize = 0;
pub(super) const PIPE_INSIDE_WALLS: usize = 1;
pub(super) const PIPE_OUTSIDE_WALLS: usize = 2;
pub(super) const PIPE_END_LINE: usize = 3;

/// A Civil 3D pipe in plan: centerline, inside and outside walls and end
/// lines, each styled by its pipe style, cut back where the pipe enters a
/// structure. `None` when its ends or size do not read.
pub(super) fn pipe(data: &ToolsetEntity, document: &document::Document, out: &mut Decoded) -> Option<()> {
    let (a3, b3) = data.pipe_ends()?;
    let (a, b) = (Vector2::new(a3.x, a3.y), Vector2::new(b3.x, b3.y));
    let handles = data.decode().handles;
    let u = unit2(b - a)?;
    let normal = Vector2::new(-u.y, u.x);
    let components = style_components(document, &handles, "AECC_PIPE_STYLE", ViewDirection::Plan);
    let structures = pipe_structures(document, &handles);
    let Some(section) = model::pipe_section(data, document) else {
        // A part definition whose sizes do not read: one line along the pipe, styled as
        // its walls (a style often hides the centerline).
        let style = component(document, components.as_deref(), PIPE_OUTSIDE_WALLS)
            .or_else(|| component(document, components.as_deref(), PIPE_CENTERLINE));
        for (p, q) in outside_footprints(a, b, &structures) {
            styled(out, style, vec![[p.x, p.y, 0.0], [q.x, q.y, 0.0]]);
        }
        return Some(());
    };
    let (outer, inner) = (section.outer.x * 2.0, section.inner.x * 2.0);
    let inside_any = |p: Vector2| structures.iter().any(|f| f.contains(p));
    let mut draw = |index: usize, offsets: &[f64]| {
        let style = component(document, components.as_deref(), index);
        for &o in offsets {
            for (p, q) in outside_footprints(a + normal * o, b + normal * o, &structures) {
                styled(out, style, vec![[p.x, p.y, 0.0], [q.x, q.y, 0.0]]);
            }
        }
    };
    draw(PIPE_CENTERLINE, &[0.0]);
    draw(PIPE_INSIDE_WALLS, &[inner / 2.0, -inner / 2.0]);
    draw(PIPE_OUTSIDE_WALLS, &[outer / 2.0, -outer / 2.0]);
    let style = component(document, components.as_deref(), PIPE_END_LINE);
    for end in [a, b] {
        if !inside_any(end) {
            let (p, q) = (end + normal * (outer / 2.0), end - normal * (outer / 2.0));
            styled(out, style, vec![[p.x, p.y, 0.0], [q.x, q.y, 0.0]]);
        }
    }
    Some(())
}

/// A structure without a drawn cache: its footprint in plan.
pub(super) fn structure(handle: u64, document: &document::Document, out: &mut Decoded) -> Option<()> {
    let points = match structure_footprint(document, handle)? {
        Footprint::Circle(c, r) => (0..=48)
            .map(|k| {
                let t = std::f64::consts::TAU * k as f64 / 48.0;
                [c.x + r * t.cos(), c.y + r * t.sin(), 0.0]
            })
            .collect(),
        Footprint::Box(lo, hi) => views::civil_of(document, handle)
            .and_then(|data| structure_outline(data, document))
            .unwrap_or_else(|| vec![[lo.x, lo.y, 0.0], [hi.x, lo.y, 0.0], [hi.x, hi.y, 0.0], [lo.x, hi.y, 0.0], [lo.x, lo.y, 0.0]]),
    };
    styled(out, Some(ProxyStyle::default()), points);
    Some(())
}

/// A pressure pipe without a drawn cache: its centerline, straight or curved.
pub(super) fn pressure_pipe(data: &ToolsetEntity, out: &mut Decoded) -> Option<()> {
    let pipe = data.pressure_pipe()?;
    let (a, b) = (pipe.start, pipe.end);
    let points = match ocs_geom::geom2d::BulgeArc::from_bulge([a.x, a.y], [b.x, b.y], pipe.bulge) {
        Some(arc) => {
            let n = ((arc.sweep.abs() / std::f64::consts::TAU * 64.0).ceil() as usize).max(2);
            (0..=n)
                .map(|k| {
                    let f = k as f64 / n as f64;
                    let t = arc.start_angle + arc.sweep * f;
                    [arc.center[0] + arc.radius * t.cos(), arc.center[1] + arc.radius * t.sin(), a.z + (b.z - a.z) * f]
                })
                .collect()
        }
        None => vec![[a.x, a.y, a.z], [b.x, b.y, b.z]],
    };
    styled(out, Some(ProxyStyle::default()), points);
    Some(())
}

/// A fitting or appurtenance without a drawn cache: a leg from its middle to each port.
pub(super) fn pressure_part(data: &ToolsetEntity, out: &mut Decoded) -> Option<()> {
    let ports = data.pressure_ports().filter(|p| !p.is_empty())?;
    let n = ports.len() as f64;
    let mid = ports.iter().fold([0.0; 3], |m, p| [m[0] + p.position.x / n, m[1] + p.position.y / n, m[2] + p.position.z / n]);
    for p in &ports {
        styled(out, Some(ProxyStyle::default()), vec![mid, [p.position.x, p.position.y, p.position.z]]);
    }
    Some(())
}
