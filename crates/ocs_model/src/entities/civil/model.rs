//! What civil objects show in a view that does not look straight down: the
//! lines of their style's model components, and their bodies.

use super::*;
use crate::entities::arch::{Body, Paint};
use glam::{DVec2, DVec3};

/// Points around a round part.
const ROUND: usize = 24;
/// The fill of a roadway shape style, after its border.
const SHAPE_FILL: usize = 1;

/// The lines `data` shows in a view that does not look straight down.
/// `None` for an object that looks the same in every view.
pub fn model(data: &ToolsetEntity, handle: u64, document: &document::Document) -> Option<Decoded> {
    match (data.civil_kind()?, data.dxf_name.as_str()) {
        (CivilKind::TinSurface | CivilKind::GridSurface, _) => {
            super::super::corridor::surface(document, Handle::new(handle)).map(|_| ()).or_else(|| surface_tin(data).map(|_| ()))?;
        }
        (CivilKind::Alignment | CivilKind::SampleLineGroup | CivilKind::Corridor | CivilKind::Parcel, _)
        | (_, "AECC_FEATURE_LINE" | "AECC_GRADING" | "AECC_COGO_POINT" | SURVEY_FIGURE) => {}
        (CivilKind::Profile, _) => return profile_chain(data, document),
        // Their body shows them.
        (_, "AECC_PIPE" | "AECC_STRUCTURE" | "AECC_PRESSUREPIPE" | "AECC_FITTING" | "AECC_APPURTENANCE") => {
            let body = part_body(data, document)?;
            return (!body.triangles.is_empty()).then(Decoded::default);
        }
        _ => return None,
    }
    decoded_in(data, handle, document, ViewDirection::Model)
}

/// A profile along its alignment, at its elevations.
fn profile_chain(data: &ToolsetEntity, document: &document::Document) -> Option<Decoded> {
    let alignment = arch_of(document, data.profile_alignment()?, CivilKind::Alignment)?;
    let components = style_components(document, &data.decode().handles, "AECC_PROFILE_STYLE", ViewDirection::Model);
    let style = component(document, components.as_deref(), 0);
    let mut out = Decoded::default();
    for run in data.profile_over(alignment) {
        styled(&mut out, style, run.into_iter().map(|p| [p.x, p.y, p.z]).collect());
    }
    Some(out)
}

/// The bodies `data` shows in a view that does not look straight down, by
/// what they are painted with.
pub fn bodies(data: &ToolsetEntity, handle: u64, document: &document::Document) -> Vec<(Paint, Body)> {
    let handles = || data.decode().handles;
    // A part's style names its solid as the only component of the model.
    let class = match (data.civil_kind(), data.dxf_name.as_str()) {
        (Some(CivilKind::TinSurface | CivilKind::GridSurface), _) => {
            let components = style_components(document, &handles(), "AECC_SURFACE_STYLE", ViewDirection::Model);
            let Some(style) = component(document, components.as_deref(), SURFACE_TRIANGLES) else { return Vec::new() };
            let built = super::super::corridor::surface(document, Handle::new(handle)).map(|b| b.1);
            let Some(tin) = built.or_else(|| surface_tin(data).map(Arc::new)) else { return Vec::new() };
            let triangles = tin.visible_triangles().map(|t| t.map(|p| DVec3::new(p.x, p.y, p.z))).collect();
            return vec![(paint(document, &style), Body { triangles, edges: Vec::new() })];
        }
        (Some(CivilKind::Corridor), _) => return corridor_bodies(data, document),
        (_, "AECC_PIPE") => "AECC_PIPE_STYLE",
        (_, "AECC_STRUCTURE") => "AECC_STUCTURE_STYLE",
        (_, "AECC_PRESSUREPIPE") => "AECC_PRESSURE_PIPE_STYLE",
        (_, "AECC_FITTING") => "AECC_FITTING_STYLE",
        (_, "AECC_APPURTENANCE") => "AECC_APPURTENANCE_STYLE",
        _ => return Vec::new(),
    };
    let components = style_components(document, &handles(), class, ViewDirection::Model);
    component(document, components.as_deref(), 0)
        .and_then(|style| Some((paint(document, &style), part_body(data, document)?)))
        .into_iter()
        .collect()
}

/// Whether `data` has other lines or a body in such a view.
pub fn has_model(data: &ToolsetEntity) -> bool {
    matches!(
        data.civil_kind(),
        Some(CivilKind::TinSurface | CivilKind::GridSurface | CivilKind::Alignment | CivilKind::SampleLineGroup | CivilKind::Corridor | CivilKind::Parcel | CivilKind::Profile)
    ) || matches!(
        data.dxf_name.as_str(),
        "AECC_FEATURE_LINE" | "AECC_GRADING" | "AECC_COGO_POINT" | SURVEY_FIGURE | "AECC_PIPE" | "AECC_STRUCTURE" | "AECC_PRESSUREPIPE" | "AECC_FITTING" | "AECC_APPURTENANCE"
    )
}

/// The points of a network part to snap to where its body is shown: the ends
/// of a pipe, the top of a structure, the ports of a fitting.
pub fn part_points(data: &ToolsetEntity, handle: u64, document: &document::Document) -> Vec<DVec3> {
    let ends = data.pipe_ends().map(|(a, b)| vec![a, b]);
    let points = ends
        .or_else(|| data.structure_position().map(|p| vec![p]))
        .or_else(|| data.pressure_ports().map(|ports| ports.iter().map(|port| port.position).collect()))
        .unwrap_or_default();
    if points.is_empty() || bodies(data, handle, document).is_empty() {
        return Vec::new();
    }
    points.into_iter().map(|p| DVec3::new(p.x, p.y, p.z)).collect()
}

fn paint(document: &document::Document, style: &ProxyStyle) -> Paint {
    use document::types::Color;
    let color = match style.color {
        ProxyColor::ByBlock => None,
        ProxyColor::ByLayer => Some(Color::ByLayer),
        ProxyColor::Aci(i) => Some(Color::Index(i)),
        ProxyColor::Rgb(r, g, b) => Some(Color::Rgb { r, g, b }),
    };
    let layer = style.layer.and_then(|i| document.layers.iter().nth(i as usize)).map(|l| l.name.clone());
    Paint { color, layer }
}

/// The body of a pipe, a structure or a pressure part.
fn part_body(data: &ToolsetEntity, document: &document::Document) -> Option<Body> {
    let point = |p: document::types::Vector3| DVec3::new(p.x, p.y, p.z);
    match data.dxf_name.as_str() {
        "AECC_PIPE" => {
            let (a, b) = data.pipe_ends()?;
            tube(&[point(a), point(b)], &pipe_section(data, document)?)
        }
        "AECC_STRUCTURE" => {
            let mut body = Body::default();
            for [top, bottom] in structure_stages(data, document)? {
                body.loft(&top, &bottom);
            }
            Some(body)
        }
        "AECC_PRESSUREPIPE" => {
            let mut drawn = Decoded::default();
            pressure_pipe(data, &mut drawn)?;
            let path: Vec<DVec3> = drawn.polylines.first()?.points.iter().map(|p| DVec3::from(*p)).collect();
            tube(&path, &pipe_section(data, document)?)
        }
        _ => {
            // A leg to each port, as wide as the port.
            let mut drawn = Decoded::default();
            pressure_part(data, &mut drawn)?;
            let unit = inches(document);
            let mut body = Body::default();
            for (leg, port) in drawn.polylines.iter().zip(data.pressure_ports()?) {
                let path: Vec<DVec3> = leg.points.iter().map(|p| DVec3::from(*p)).collect();
                if let Some(leg) = tube(&path, &PipeSection::round(port.outside_diameter * unit, port.wall_thickness * unit)) {
                    body.triangles.extend(leg.triangles);
                    body.edges.extend(leg.edges);
                }
            }
            Some(body)
        }
    }
}

/// A pipe cut across: half its width and half its height, outside and
/// inside, and whether its corners are square.
pub(super) struct PipeSection {
    pub outer: DVec2,
    pub inner: DVec2,
    square: bool,
}

impl PipeSection {
    fn round(outside: f64, wall: f64) -> Self {
        let outer = DVec2::splat(outside / 2.0);
        Self { outer, inner: outer - wall, square: false }
    }

    /// The outline of half the size `half`, across and up.
    fn outline(&self, half: DVec2) -> Vec<DVec2> {
        if self.square {
            return [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| half * DVec2::new(x, y)).to_vec();
        }
        (0..ROUND).map(|i| half * DVec2::from_angle(std::f64::consts::TAU * i as f64 / ROUND as f64)).collect()
    }
}

/// The section of a pipe or a pressure pipe.
pub(super) fn pipe_section(data: &ToolsetEntity, document: &document::Document) -> Option<PipeSection> {
    if let Some(pipe) = data.pressure_pipe() {
        let unit = inches(document);
        return Some(PipeSection::round(pipe.outside_diameter * unit, pipe.wall_thickness * unit));
    }
    let handles = data.decode().handles;
    let size = part_size(document, &handles);
    let of = |name: &str| size.get(name).copied().filter(|v| v.is_finite() && *v > 0.0);
    let inner = match (of("PipeInnerWidth"), of("PipeInnerHeight")) {
        (Some(width), Some(height)) => DVec2::new(width, height) / 2.0,
        _ => DVec2::splat(of("PipeInnerDiameter").or_else(|| of("BodyGeometry_Diameter"))? / 2.0),
    };
    // ponytail: an egg-shaped or arched pipe is drawn as the ellipse of its
    // width and height; its arcs' sizes share one name in the part.
    let square = handles
        .iter()
        .filter_map(|h| object_arch(document, *h))
        .find(|o| o.dxf_name == "AECC_NETWORK_PART_DEF")
        .is_some_and(|part| part.decode().strings.iter().any(|s| s == "SweptShape_Rectangular"));
    Some(PipeSection { outer: inner + of("WallThickness").unwrap_or(0.0), inner, square })
}

/// Drawing units in an inch, which pressure parts keep their sizes in.
fn inches(document: &document::Document) -> f64 {
    // ponytail: as `part_size`, a unitless drawing keeps the part's numbers.
    crate::entities::units::insunits_to_mm(document.header.insertion_units).map_or(1.0, |mm| 25.4 / mm)
}

/// The walls of a pipe along `path`.
fn tube(path: &[DVec3], section: &PipeSection) -> Option<Body> {
    let PipeSection { outer, inner, .. } = *section;
    let narrowest = outer.min_element();
    if narrowest.is_nan() || narrowest <= 0.0 || path.len() < 2 {
        return None;
    }
    let ways: Vec<DVec3> = path.windows(2).map(|w| (w[1] - w[0]).try_normalize()).collect::<Option<_>>()?;
    let rings = |k: usize| {
        let way = (ways[k.saturating_sub(1)] + ways[k.min(ways.len() - 1)]).normalize_or(ways[0]);
        let side = way.cross(if way.z.abs() < 0.999 { DVec3::Z } else { DVec3::X }).normalize();
        let up = side.cross(way);
        let ring = |half: DVec2| -> Vec<DVec3> { section.outline(half).into_iter().map(|p| path[k] + side * p.x + up * p.y).collect() };
        let mut rings = vec![ring(outer)];
        if inner.min_element() > 0.0 && inner.x < outer.x {
            rings.push(ring(inner));
        }
        rings
    };
    let all: Vec<Vec<Vec<DVec3>>> = (0..path.len()).map(rings).collect();
    let mut body = Body::default();
    for pair in all.windows(2) {
        body.loft(&pair[0], &pair[1]);
    }
    // Its ends, and four lines along it, not every joint of a bend.
    body.edges.clear();
    for ring in all.first().into_iter().chain(all.last()).flatten() {
        body.edges.extend((0..ring.len()).map(|i| [ring[i], ring[(i + 1) % ring.len()]]));
    }
    for pair in all.windows(2) {
        body.edges.extend((0..4).map(|q| q * pair[0][0].len() / 4).map(|i| [pair[0][0][i], pair[1][0][i]]));
    }
    Some(body)
}

/// The outlines a structure runs between from its rim, where it stands, down:
/// its frame, its cone and its barrel, or the box around it.
pub(super) fn structure_stages(data: &ToolsetEntity, document: &document::Document) -> Option<Vec<[Vec<Vec<DVec3>>; 2]>> {
    let at = data.structure_position()?;
    let turn = DVec2::from_angle(data.network_part_rotation().unwrap_or(0.0));
    let size = part_size(document, &data.decode().handles);
    let of = |name: &str| size.get(name).copied().filter(|v| *v > 0.0);
    let ring = |outline: &[DVec2], depth: f64| -> Vec<Vec<DVec3>> {
        vec![outline.iter().map(|p| (DVec2::new(at.x, at.y) + turn.rotate(*p)).extend(at.z - depth)).collect()]
    };
    let round = |d: f64| -> Vec<DVec2> {
        (0..ROUND).map(|i| DVec2::from_angle(std::f64::consts::TAU * i as f64 / ROUND as f64) * (d / 2.0)).collect()
    };
    let rectangle = |l: f64, w: f64| -> Vec<DVec2> {
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| DVec2::new(x * l / 2.0, y * w / 2.0)).to_vec()
    };
    let barrel = match of("StructDiameter") {
        Some(d) => round(d),
        None => rectangle(of("StructLength")?, of("StructWidth")?),
    };
    let height = of("StructHeight")?;
    let frame = of("StructFrameDiameter").map(|d| (round(d), d)).or_else(|| {
        let (l, w) = (of("StructFrameLength")?, of("StructFrameWidth")?);
        Some((rectangle(l, w), l.hypot(w)))
    });
    let mut stages = Vec::new();
    let mut top = 0.0;
    if let (Some((outline, across)), Some(tall)) = (frame, of("StructFrameHeight").filter(|h| *h < height)) {
        stages.push([ring(&outline, 0.0), ring(&outline, tall)]);
        top = tall;
        // ponytail: an eccentric cone is drawn centred; the part keeps its
        // offset under a name it shares with other lengths.
        if let Some(cone) = of("StructConeHeight").filter(|h| top + h < height && barrel.len() == ROUND) {
            let narrow = round(across + 2.0 * of("WallThickness").unwrap_or(0.0));
            stages.push([ring(&narrow, top), ring(&barrel, top + cone)]);
            top += cone;
        }
    }
    stages.push([ring(&barrel, top), ring(&barrel, height)]);
    Some(stages)
}

/// The shapes of a corridor's subassemblies at its built stations, each with
/// the shape styles its codes take.
pub(super) fn corridor_shapes(data: &ToolsetEntity, document: &document::Document) -> Vec<(crate::entities::corridor::Shapes, Vec<u64>)> {
    let shapes = match super::super::corridor::shown(document, data) {
        Some(drawn) => Arc::new(drawn.shapes.clone()),
        // ponytail: kept with the corridor's record alone, as its links are.
        None => cached(data, 6, |data| Some(Arc::new(stored_shapes(data, document)?))),
    };
    let handles = body_handles(data);
    let code_set = handles.get(2).and_then(|h| object_arch(document, *h)).filter(|o| o.dxf_name == "AECC_ROADWAY_STYLE_SET");
    let entries = code_set.map(|c| c.code_set()).unwrap_or_default();
    let defaults = code_set.map(|c| c.code_set_defaults()).unwrap_or_default();
    let styles = |codes: &[String]| code_set_styles(document, &entries, &defaults, codes, "AECC_ROADWAYSHAPE_STYLE", 2, 5);
    shapes.iter().map(|shape| (shape.clone(), styles(&shape.0))).collect()
}

/// The shapes of a corridor's subassemblies between its built stations, in
/// the fill of their code's style.
fn corridor_bodies(data: &ToolsetEntity, document: &document::Document) -> Vec<(Paint, Body)> {
    let mut all: Vec<(Paint, Body)> = Vec::new();
    for ((_, rings), styles) in corridor_shapes(data, document).iter() {
        let Some(style) = styles.last().and_then(|s| style_component(document, *s, SHAPE_FILL, ViewDirection::Model)) else {
            continue;
        };
        let paint = paint(document, &style);
        let at = all.iter().position(|(known, _)| *known == paint).unwrap_or_else(|| {
            all.push((paint, Body::default()));
            all.len() - 1
        });
        let ring = |ring: &[[f64; 3]]| vec![ring.iter().map(|p| DVec3::from(*p)).collect::<Vec<_>>()];
        for pair in rings.windows(2).filter(|pair| pair[0].len() == pair[1].len()) {
            all[at].1.loft(&ring(&pair[0]), &ring(&pair[1]));
        }
    }
    all
}

/// The shapes of the stations a corridor's record keeps: the codes of each,
/// and its outline at every station it runs through.
fn stored_shapes(data: &ToolsetEntity, document: &document::Document) -> Option<Vec<crate::entities::corridor::Shapes>> {
    let runs = baseline_runs(data, document)?;
    let mut found = crate::entities::corridor::ShapeRuns::default();
    for section in data.corridor_sections() {
        let Some(Some(run)) = runs.get(section.baseline) else { continue };
        let mut baseline = OnBaseline::new(run);
        for (part, applied) in section.subassemblies.iter().enumerate() {
            for (index, shape) in applied.shapes.iter().enumerate() {
                let links = shape.links.iter().filter_map(|l| applied.links.get(*l)).map(|l| l.points.as_slice());
                let outline = outline(links)
                    .and_then(|ring| ring.into_iter().map(|i| baseline.place(applied.points.get(i)?)).collect::<Option<Vec<_>>>());
                if let Some(outline) = outline {
                    found.add((section.baseline, section.region, part, index), &shape.codes, outline);
                }
            }
        }
    }
    Some(found.done())
}

/// The points around the area `links` bound, put end to end.
pub(in crate::entities) fn outline<'a>(links: impl Iterator<Item = &'a [usize]>) -> Option<Vec<usize>> {
    let mut left: Vec<Vec<usize>> = links.map(<[usize]>::to_vec).filter(|l| l.len() > 1).collect();
    if left.is_empty() {
        return None;
    }
    let mut ring = left.remove(0);
    while !left.is_empty() {
        let end = *ring.last()?;
        let next = left.iter().position(|l| l.first() == Some(&end) || l.last() == Some(&end))?;
        let mut link = left.remove(next);
        if link[0] != end {
            link.reverse();
        }
        ring.extend(&link[1..]);
    }
    if ring.first() == ring.last() {
        ring.pop();
    }
    (ring.len() > 2).then_some(ring)
}
