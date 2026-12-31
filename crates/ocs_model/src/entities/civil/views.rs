//! What the views of sections and profiles show: the ground and the corridor
//! a sample line cuts, the network parts drawn along a profile and the volumes
//! of a mass haul.

use super::model::{corridor_shapes, pipe_section, structure_stages};
use super::*;
use glam::DVec2;

const SECTION_LINE: usize = 0;
const MASS_HAUL_LINE: usize = 0;
const SHAPE_BORDER: usize = 0;
const SHAPE_FILL: usize = 1;
/// A part of a network drawn in a profile view, which names the part.
const PROFILE_PART: &str = "AECC_GRAPH_PROFILE_NETWORK_PART";
/// The elevations the application rounds a section view's range out to.
const STEP: f64 = 10.0;

/// The fields of a view's titles.
const ALIGNMENT_NAME: u32 = 67_194_883;
const PROFILE_LOWEST: u32 = 33_652_741;
const SECTION_STATION: u32 = 33_673_217;
const SECTION_LOWEST: u32 = 33_673_218;
const SECTION_SCALE_UP: u32 = 33_640_465;
const SECTION_SCALE_ALONG: u32 = 33_768_386;

/// What the fields of a profile view's titles read.
pub(super) fn profile_field<'a>(frame: &'a ProfileViewFrame, handles: &'a [u64], document: &'a document::Document) -> impl Fn(u32, &[u32]) -> Option<String> + 'a {
    move |property, options| match property {
        ALIGNMENT_NAME => handles.iter().find_map(|h| arch_of(document, *h, CivilKind::Alignment))?.alignment_name(),
        PROFILE_LOWEST => Some(LabelPart::format_value(options, frame.elevation_min)),
        _ => None,
    }
}

pub(super) fn civil_of(document: &document::Document, handle: u64) -> Option<&ToolsetEntity> {
    match document.get_entity(Handle::new(handle))? {
        EntityType::Extended(entity) => match &entity.data {
            ExtendedEntityData::Civil(data) => Some(data),
            _ => None,
        },
        _ => None,
    }
}

/// The objects a view shows that it does not name itself: they change it
/// with them.
pub fn view_sources(data: &ToolsetEntity, document: &document::Document) -> Vec<u64> {
    let handles = data.decode().handles;
    let mut found = Vec::new();
    // Profiles that follow a surface change with it, in the view, its labels
    // and its bands.
    if data.dxf_name == "AECC_PROFILE_VIEW" || data.dxf_name.contains("LABEL") {
        found.extend(super::ground::ground_sources(document, &handles));
        let views = handles.iter().filter_map(|h| arch_of(document, *h, CivilKind::ProfileView));
        found.extend(views.flat_map(|view| super::ground::ground_sources(document, &view.decode().handles)));
    }
    for handle in handles {
        let Some(named) = civil_of(document, handle) else { continue };
        match (data.dxf_name.as_str(), named.dxf_name.as_str()) {
            ("AECC_GRAPH_SECTION_VIEW", "AECC_SAMPLE_LINE") => {
                found.push(handle);
                for group in named.decode().handles {
                    if let Some(group) = arch_of(document, group, CivilKind::SampleLineGroup) {
                        found.extend(group.decode().handles.into_iter().filter(|h| arch_of(document, *h, CivilKind::Alignment).is_some()));
                    }
                }
            }
            ("AECC_GRAPH_SECTION_VIEW", "AECC_SECTION" | "AECC_SECTION_CORRIDOR") => {
                found.push(handle);
                found.extend(named.decode().handles.into_iter().filter(|h| is_source(document, *h)));
            }
            ("AECC_PROFILE_VIEW", PROFILE_PART) => {
                found.push(handle);
                found.extend(named.decode().handles.into_iter().filter(|h| civil_of(document, *h).is_some()));
            }
            _ => {}
        }
    }
    found
}

fn is_source(document: &document::Document, handle: u64) -> bool {
    matches!(
        civil_of(document, handle).and_then(|source| source.civil_kind()),
        Some(CivilKind::TinSurface | CivilKind::GridSurface | CivilKind::Corridor)
    )
}

/// Where a sample line runs: its vertices from left to right by their offset
/// from the alignment.
fn sample_line_path(line: &ToolsetEntity, document: &document::Document) -> Option<Vec<(f64, Vector2)>> {
    let vertices = line.sample_line_vertices()?;
    let group = line.decode().handles.into_iter().find_map(|h| arch_of(document, h, CivilKind::SampleLineGroup))?;
    let alignment = group.decode().handles.into_iter().find_map(|h| arch_of(document, h, CivilKind::Alignment))?;
    let path = crate::entities::corridor::path(alignment).ok()?;
    let place = |&(offset, ahead): &(f64, f64)| {
        let at = path.at(vertices.station + ahead)?;
        // Offsets grow to the right.
        Some((offset, Vector2::new(at.point[0] + at.direction[1] * offset, at.point[1] - at.direction[0] * offset)))
    };
    vertices.left.iter().rev().chain([&(0.0, 0.0)]).chain(&vertices.right).map(place).collect()
}

/// The view of the mass haul of a sample line group: volumes over the stations
/// of its alignment.
pub(super) fn mass_haul_view(data: &ToolsetEntity, document: &document::Document, out: &mut Decoded) -> Option<()> {
    let frame = data.mass_haul_view_frame()?;
    let handles = data.decode().handles;
    let style = handles.iter().filter_map(|h| object_arch(document, *h)).find(|o| o.dxf_name == "AECC_MASS_HAUL_VIEW_STYLE");
    // The view names its line, the line its group, the group its alignment.
    let named = |of: &ToolsetEntity, class: &str| of.decode().handles.into_iter().filter_map(|h| civil_of(document, h)).find(|named| named.dxf_name == class);
    let alignment = named(data, "AECC_MASSHAULLINE")
        .and_then(|line| line.decode().handles.into_iter().find_map(|h| arch_of(document, h, CivilKind::SampleLineGroup)))
        .and_then(|group| alignment_among(document, &group.decode().handles));
    let at = |station: f64, volume: f64| {
        let p = frame.to_drawing(station, volume);
        [p.x, p.y, 0.0]
    };
    let range = (frame.station_min, frame.station_max, frame.volume_min, frame.volume_max);
    let field = |property: u32, _: &[u32]| (property == ALIGNMENT_NAME).then(|| alignment?.alignment_name()).flatten();
    graph(document, style, GraphPlace { range, at: &at, marks: &[] }, &shown_stations(alignment), &field, out);
    Some(())
}

/// A mass haul line in every view that names it.
// ponytail: the line alone; its free haul line and areas are computed by the
// application and come with the picture it saves. Views are found by a scan of
// the drawing: keep an index if a drawing with many of them slows down.
pub(super) fn mass_haul_line(data: &ToolsetEntity, handle: u64, document: &document::Document, out: &mut Decoded) -> Option<()> {
    let run: Vec<[f64; 2]> = data.mass_haul_points().into_iter().map(|p| [p.x, p.y]).collect();
    // Its style has components for profiles alone.
    let components = style_components(document, &data.decode().handles, "AECC_MASS_HAUL_LINE_STYLE", ViewDirection::Profile);
    let style = component(document, components.as_deref(), MASS_HAUL_LINE);
    for entity in document.entities() {
        let Some(view) = civil_of(document, entity.common().handle.value()).filter(|view| view.dxf_name == "AECC_MASS_HAUL_VIEW") else { continue };
        let Some(frame) = view.mass_haul_view_frame().filter(|_| view.decode().handles.contains(&handle)) else { continue };
        for part in between(&run, frame.station_min, frame.station_max) {
            let points = part.into_iter().map(|[station, volume]| frame.to_drawing(station, volume)).map(|p| [p.x, p.y, 0.0]);
            styled(out, style, points.collect());
        }
    }
    Some(())
}

/// The parts of `run` between the first coordinates `low` and `high`.
pub(super) fn between(run: &[[f64; 2]], low: f64, high: f64) -> Vec<Vec<[f64; 2]>> {
    let mut out: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut open = false;
    for w in run.windows(2) {
        let ([ax, ay], [bx, by]) = (w[0], w[1]);
        let (mut from, mut to) = (0.0f64, 1.0f64);
        let d = bx - ax;
        if d == 0.0 {
            if ax < low || ax > high {
                to = -1.0;
            }
        } else {
            let (p, q) = ((low - ax) / d, (high - ax) / d);
            from = from.max(p.min(q));
            to = to.min(p.max(q));
        }
        if from > to {
            open = false;
            continue;
        }
        let at = |t: f64| if t <= 0.0 { w[0] } else if t >= 1.0 { w[1] } else { [ax + d * t, ay + (by - ay) * t] };
        if !open || from > 0.0 {
            out.push(vec![at(from)]);
        }
        if let Some(last) = out.last_mut() {
            last.push(at(to));
        }
        open = to >= 1.0;
    }
    out
}

/// The outlines of a corridor's shapes where the line `path` cuts them, by
/// offset and elevation, each with its shape styles.
fn cut_shapes(corridor: &ToolsetEntity, path: &[(f64, Vector2)], document: &document::Document) -> Vec<(Vec<u64>, Vec<[f64; 2]>)> {
    let mut out = Vec::new();
    for ((_, rings), styles) in corridor_shapes(corridor, document) {
        let mut last = None;
        for (index, pair) in rings.windows(2).enumerate().filter(|(_, pair)| pair[0].len() == pair[1].len()) {
            // Where the line runs along a station both of its sides meet it.
            if last.is_some_and(|last| last + 1 == index) {
                continue;
            }
            let cut = path.windows(2).enumerate().find_map(|(k, w)| {
                let ((o0, a), (o1, b)) = (w[0], w[1]);
                let (a, b) = (DVec2::new(a.x, a.y), DVec2::new(b.x, b.y));
                let way = (b - a).try_normalize()?;
                let side = |p: &[f64; 3]| way.perp_dot(DVec2::new(p[0], p[1]) - a);
                let ring: Vec<[f64; 2]> = pair[0]
                    .iter()
                    .zip(&pair[1])
                    .map(|(p, q)| {
                        let (from, to) = (side(p), side(q));
                        let t = if (from - to).abs() < 1e-9 { if from.abs() < 1e-6 { 0.0 } else { return None } } else { from / (from - to) };
                        if !(-1e-6..=1.0 + 1e-6).contains(&t) {
                            return None;
                        }
                        let at = DVec2::new(p[0], p[1]).lerp(DVec2::new(q[0], q[1]), t);
                        Some([o0 + (at - a).dot(way) / a.distance(b) * (o1 - o0), p[2] + (q[2] - p[2]) * t])
                    })
                    .collect::<Option<_>>()?;
                let middle = ring.iter().map(|p| p[0]).sum::<f64>() / ring.len() as f64;
                ((k == 0 || middle >= o0) && (k + 2 == path.len() || middle < o1)).then_some(ring)
            });
            if let Some(ring) = cut {
                last = Some(index);
                out.push((styles.clone(), ring));
            }
        }
    }
    out
}

/// A section view without a drawn cache: its graph, and what its sample
/// line cuts of the surfaces and corridors sampled.
pub(super) fn section_view(data: &ToolsetEntity, document: &document::Document, out: &mut Decoded) -> Option<()> {
    let mut frame = data.section_view_frame()?;
    let handles = data.decode().handles;
    let view_style = handles.iter().filter_map(|h| object_arch(document, *h)).find(|o| o.dxf_name == "AECC_SECTION_VIEW_STYLE");
    let line = handles.iter().filter_map(|h| civil_of(document, *h)).find(|e| e.dxf_name == "AECC_SAMPLE_LINE");
    let path = line.and_then(|line| sample_line_path(line, document));
    let mut lines: Vec<(Option<ProxyStyle>, Vec<[f64; 2]>)> = Vec::new();
    let mut shapes = Vec::new();
    let mut sampled = false;
    for section in handles.iter().filter_map(|h| civil_of(document, *h)) {
        if !matches!(section.dxf_name.as_str(), "AECC_SECTION" | "AECC_SECTION_CORRIDOR") {
            continue;
        }
        let named = section.decode().handles;
        let components = style_components(document, &named, "AECC_SECTION_STYLE", ViewDirection::Section);
        let style = component(document, components.as_deref(), SECTION_LINE);
        if let Some(stored) = section.section_geometry().filter(|g| !g.points.is_empty()) {
            sampled = true;
            for (from, to) in &stored.links {
                let ends = [from, to].map(|i| stored.points.get(*i as usize).map(|p| [p.x, p.y]));
                let [Some(from), Some(to)] = ends else { continue };
                match lines.last_mut() {
                    Some((_, run)) if run.last() == Some(&from) => run.push(to),
                    _ => lines.push((style, vec![from, to])),
                }
            }
            continue;
        }
        // Not sampled yet, or a corridor's, which keeps nothing: cut here.
        let Some(path) = &path else { continue };
        for source in named.into_iter().filter(|h| is_source(document, *h)) {
            if let Some(corridor) = arch_of(document, source, CivilKind::Corridor) {
                shapes.extend(cut_shapes(corridor, path, document));
            } else if let Some(surface) = surface_cutter(document, Handle::new(source)) {
                let plan: Vec<ocs_tin::Vector2> = path.iter().map(|(_, p)| ocs_tin::Vector2 { x: p.x, y: p.y }).collect();
                let offset = |chainage: f64| {
                    let mut left = chainage;
                    for w in path.windows(2) {
                        let length = w[0].1.distance(&w[1].1);
                        if left <= length && length > 0.0 {
                            return w[0].0 + (w[1].0 - w[0].0) * left / length;
                        }
                        left -= length;
                    }
                    path.last().map_or(0.0, |p| p.0)
                };
                for run in surface.cut(&plan).unwrap_or_default() {
                    lines.push((style, run.iter().map(|p| [offset(p.chainage), p.position.z]).collect()));
                }
            }
        }
    }
    if !sampled {
        // The application gives the view its elevations when it samples.
        let heights = lines.iter().flat_map(|(_, run)| run).chain(shapes.iter().flat_map(|(_, ring)| ring)).map(|p| p[1]);
        let (low, high) = heights.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), z| (low.min(z), high.max(z)));
        if low <= high {
            let tall = (frame.elevation_max - frame.elevation_min).max(((high - low) / STEP).ceil() * STEP + STEP);
            frame.elevation_min = (((low + high - tall) / 2.0) / STEP).round() * STEP;
            frame.elevation_max = frame.elevation_min + tall;
        }
    }
    let at = |offset: f64, elevation: f64| {
        let p = frame.to_drawing(offset, elevation);
        [p.x, p.y, 0.0]
    };
    let (low, high) = (frame.offset_min, frame.offset_max);
    let alignment = line
        .and_then(|line| line.decode().handles.into_iter().find_map(|h| arch_of(document, h, CivilKind::SampleLineGroup)))
        .and_then(|group| group.decode().handles.into_iter().find_map(|h| arch_of(document, h, CivilKind::Alignment)));
    let station = line.and_then(|line| line.sample_line_station());
    let scale = drawing_scale(document);
    let field = |property: u32, options: &[u32]| {
        let value = match property {
            SECTION_STATION => shown_stations(alignment)(station?),
            SECTION_LOWEST => frame.elevation_min,
            ALIGNMENT_NAME => return alignment?.alignment_name(),
            SECTION_SCALE_UP => scale / frame.vertical_scale,
            SECTION_SCALE_ALONG => scale,
            _ => return None,
        };
        Some(LabelPart::format_value(options, value))
    };
    let range = (low, high, frame.elevation_min, frame.elevation_max);
    graph(document, view_style, GraphPlace { range, at: &at, marks: &[] }, &|v| v, &field, out);
    for (styles, ring) in shapes {
        for style in styles {
            if let Some(fill) = style_component(document, style, SHAPE_FILL, ViewDirection::Section) {
                let flat = vec![ring.iter().map(|p| at(p[0], p[1])).collect::<Vec<_>>()];
                let tris = ocs_geom::space::polygon::triangulate_rings(&flat, ocs_geom::geom2d::Tolerance::default());
                out.fills.push(crate::entities::proxy_graphics::ProxyFill { tris, style: fill });
            }
            let border = ring.iter().chain(ring.first()).map(|p| at(p[0], p[1])).collect();
            styled(out, style_component(document, style, SHAPE_BORDER, ViewDirection::Section), border);
        }
    }
    for (style, run) in lines {
        for run in between(&run, low, high) {
            styled(out, style, run.into_iter().map(|p| at(p[0], p[1])).collect());
        }
    }
    Some(())
}

/// The pipes and structures a profile view shows, along its alignment.
pub(super) fn parts_in_profile(frame: &ProfileViewFrame, handles: &[u64], document: &document::Document, out: &mut Decoded) -> Option<()> {
    let parts: Vec<&ToolsetEntity> = handles
        .iter()
        .filter_map(|h| civil_of(document, *h))
        .filter(|shown| shown.dxf_name == PROFILE_PART)
        .flat_map(|shown| shown.decode().handles)
        .filter_map(|h| civil_of(document, h))
        .collect();
    if parts.is_empty() {
        return None;
    }
    let path = crate::entities::corridor::path(handles.iter().find_map(|h| arch_of(document, *h, CivilKind::Alignment))?).ok()?;
    let mut draw = |style: Option<ProxyStyle>, run: &[[f64; 2]]| {
        for run in between(run, frame.station_min, frame.station_max) {
            let at = |p: [f64; 2]| {
                let p = frame.to_drawing(p[0], p[1]);
                [p.x, p.y, 0.0]
            };
            styled(out, style, run.into_iter().map(at).collect());
        }
    };
    for part in parts {
        let named = part.decode().handles;
        let components = |class: &str| style_components(document, &named, class, ViewDirection::Profile);
        let ends = part.pipe_ends().map(|ends| (ends, "AECC_PIPE_STYLE"));
        let ends = ends.or_else(|| part.pressure_pipe().map(|pipe| ((pipe.start, pipe.end), "AECC_PRESSURE_PIPE_STYLE")));
        if let Some(((a, b), class)) = ends {
            let (Some(from), Some(to)) = (path.station_of([a.x, a.y]), path.station_of([b.x, b.y])) else { continue };
            let components = components(class);
            let style = |index| component(document, components.as_deref(), index);
            draw(style(PIPE_CENTERLINE), &[[from, a.z], [to, b.z]]);
            let Some(section) = pipe_section(part, document) else { continue };
            let (outer, inner) = (section.outer.y, section.inner.y);
            // A radius square to the pipe, measured straight up.
            let up = if from == to { 1.0 } else { ((b.z - a.z) / (to - from)).hypot(1.0) };
            for (index, radius) in [(PIPE_INSIDE_WALLS, inner), (PIPE_OUTSIDE_WALLS, outer)] {
                for r in [radius * up, -radius * up] {
                    draw(style(index), &[[from, a.z + r], [to, b.z + r]]);
                }
            }
            for (station, z) in [(from, a.z), (to, b.z)] {
                draw(style(PIPE_END_LINE), &[[station, z + outer * up], [station, z - outer * up]]);
            }
        } else if let Some(at) = part.structure_position() {
            let Some((station, placed)) = path.station_of([at.x, at.y]).and_then(|s| Some((s, path.at(s)?))) else { continue };
            let components = components("AECC_STUCTURE_STYLE");
            let style = component(document, components.as_deref(), 0);
            let along = DVec2::from(placed.direction);
            for stage in structure_stages(part, document).unwrap_or_default() {
                let reach = stage.map(|rings| {
                    let ring = &rings[0];
                    let across = ring.iter().map(|p| (DVec2::new(p.x, p.y) - DVec2::new(at.x, at.y)).dot(along));
                    let (low, high) = across.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), v| (low.min(v), high.max(v)));
                    (station + low, station + high, ring[0].z)
                });
                let [(a0, a1, az), (b0, b1, bz)] = reach;
                draw(style, &[[a0, az], [a1, az], [b1, bz], [b0, bz], [a0, az]]);
            }
        }
    }
    Some(())
}
