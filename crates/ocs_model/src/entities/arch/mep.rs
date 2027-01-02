//! What ducts, pipes, conduits, cable trays, their fittings, wires, labels
//! and devices draw, rebuilt from their records. Runs and fittings are
//! sections swept along guides; devices and equipment show the view blocks
//! of their style.

use super::body::Body;
use super::{arch_entity, arch_object, object_record, placed_block, ring_points, vec3, Frame, Line};
use crate::entities::proxy_graphics::{ProxyStyle, ProxyText};
use crate::entities::underlay::plain_number;
use document::classes::aec::{AecRecord, AecValue};
use document::classes::ToolsetEntity;
use document::entities::Insert;
use document::types::Handle;
use document::{Document, EntityType};
use glam::{DAffine3, DVec2, DVec3};
use std::f64::consts::TAU;

/// The sides of a round section, as many as leave it smooth.
const SIDES: usize = 32;
/// The longest turn drawn as a straight piece.
const TURN: f64 = TAU / 48.0;
/// The view directions of a style: seen from above, and from any other side.
const FROM_ABOVE: i32 = 1;
const FROM_ELSEWHERE: i32 = 64 | 4 | 8 | 16 | 32;

/// Sections along guides the object holds itself.
fn is_run(class: &str) -> bool {
    matches!(class, "AECB_DUCT" | "AECB_PIPE" | "AECB_CONDUIT" | "AECB_CABLETRAY" | "AECB_DUCTFLEX" | "AECB_PIPEFLEX")
}

/// Sections along guides its definition holds.
fn is_fitting(class: &str) -> bool {
    matches!(class, "AECB_DUCTFITTING" | "AECB_PIPEFITTING" | "AECB_CONDUITFITTING" | "AECB_CABLETRAYFITTING")
}

pub(super) fn is_solid(class: &str) -> bool {
    is_run(class) || is_fitting(class)
}

/// The kinds that show the blocks of their style.
pub(super) fn has_blocks(class: &str) -> bool {
    matches!(class, "AECB_DEVICE" | "AECB_PANEL" | "AECB_MVPART" | "AECB_SCHEMATICPIPEFITTING" | "AECB_LABEL_CURVE")
}

// ── Blocks of a style ───────────────────────────────────────────────────────

/// The block of `style` for one of `directions`, by the first of the kinds of
/// representation in `ends` it has one for.
fn view_of(style: &AecRecord, document: &Document, directions: i32, ends: &[&str]) -> Option<(Handle, [f64; 3], i32)> {
    ends.iter().find_map(|end| {
        let view = style.items("views").find(|view| {
            let representation = view.reference("display_rep").and_then(|handle| arch_object(document, handle));
            view.integer("directions").is_some_and(|d| d & directions != 0)
                && representation.is_some_and(|object| object.dxf_name.ends_with(end))
        })?;
        let (scale, unit) = (view.point("scale")?, view.real("unit_scale")?);
        Some((view.reference("block")?, [scale.x * unit, scale.y * unit, scale.z * unit], view.integer("flags")?))
    })
}

/// The symbols an object of these kinds shows in plan.
pub(super) fn blocks(class: &str, entity: &EntityType, body: &AecRecord, document: &Document) -> Option<Vec<Insert>> {
    /// The size of the symbol is the one on the sheet.
    const PLOTTED: i32 = 2;
    let style = object_record(document, body.reference("style")?)?;
    let style = style.body()?;
    if class == "AECB_LABEL_CURVE" {
        let block = style.reference("block").filter(|block| block.is_valid())?;
        let frame = on_curve(body, document)?;
        let (size, sheet) = (style.point("scale")?, Sheet::read(document));
        return Some(placed_block(entity, document, block, &frame, [size.x, size.y, size.z].map(|v| v * sheet.scale)).into_iter().collect());
    }
    let (block, scale, flags) = view_of(style, document, FROM_ABOVE, &["_PLAN", "_2LINE", "_1LINE", "FITTING", "_RCP", "_SCHEMATIC"])?;
    let by = if flags & PLOTTED != 0 { Sheet::read(document).scale } else { 1.0 };
    Some(placed_block(entity, document, block, &Frame::read(body)?, scale.map(|v| v * by)).into_iter().collect())
}

/// The block an object of these kinds shows as its model.
pub(super) fn model_block(entity: &EntityType, body: &AecRecord, document: &Document) -> Option<Insert> {
    let style = object_record(document, body.reference("style")?)?;
    let (block, scale, _) = view_of(style.body()?, document, FROM_ELSEWHERE, &["_MODEL"])?;
    let mut frame = Frame::read(body)?;
    // A device keeps its height beside its place in the plan.
    if frame.origin.z == 0.0 {
        frame.origin += frame.z * body.real("elevation").unwrap_or(0.0);
    }
    placed_block(entity, document, block, &frame, scale)
}

// ── Labels ──────────────────────────────────────────────────────────────────

/// How large the drawing sets its symbols and texts.
struct Sheet {
    scale: f64,
    text: f64,
}

impl Sheet {
    fn read(document: &Document) -> Self {
        let setup = document.objects.keys().find_map(|handle| {
            let object = arch_object(document, *handle).filter(|object| object.dxf_name == "AEC_VARS_DWG_SETUP")?;
            let record = object.native_record().ok()?;
            Some(Self { scale: record.real("drawing_scale")?, text: record.real("annotation_height")? })
        });
        let known = setup.filter(|setup| setup.scale > 0.0 && setup.text > 0.0);
        known.unwrap_or_else(|| {
            let scale = crate::entities::civil::drawing_scale(document);
            Self { scale, text: 0.0025 / crate::entities::civil::metres_per_unit(document) }
        })
    }
}

/// The way through the middle of a run, in its own axes.
fn path(class: &str, run: &AecRecord) -> Option<Vec<DVec3>> {
    Some(match class {
        "AECB_SCHEMATIC_PIPE" => schematic(run)?.into_iter().flatten().collect(),
        _ => guides(run).iter().flat_map(Guide::stations).map(|station| station.at).collect(),
    })
}

fn length_of(path: &[DVec3]) -> f64 {
    path.windows(2).map(|ends| ends[0].distance(ends[1])).sum()
}

/// The length of a run.
pub(super) fn length(document: &Document, run: Handle) -> Option<f64> {
    let data = arch_entity(document, run)?;
    Some(length_of(&path(&data.dxf_name, data.native_record().ok()?.body()?)?)).filter(|length| *length > 0.0)
}

/// Where a label stands on the run it names, its X axis the way the text reads.
fn on_curve(body: &AecRecord, document: &Document) -> Option<Frame> {
    let curve = arch_entity(document, body.reference("curve")?)?;
    let record = curve.native_record().ok()?;
    let run = record.body()?;
    let frame = Frame::read(run)?;
    let position = body.items("anchors").next();
    let mut left = position.and_then(|anchor| anchor.real("distance")).unwrap_or(0.0);
    let path = path(&curve.dxf_name, run)?;
    let length = length_of(&path);
    if left < 0.0 {
        left += length;
    }
    let mut place = None;
    for ends in path.windows(2) {
        let step = ends[0].distance(ends[1]);
        if step > 0.0 {
            place = Some((ends[0].lerp(ends[1], (left / step).clamp(0.0, 1.0)), (ends[1] - ends[0]) / step));
            if left <= step {
                break;
            }
            left -= step;
        }
    }
    let (at, way) = place?;
    let world = |v: DVec3| frame.x * v.x + frame.y * v.y + frame.z * v.z;
    let way = world(way);
    let flat = way.truncate().try_normalize()?;
    // A text reads from the left or from below.
    let flat = if flat.x < -1e-9 || (flat.x.abs() <= 1e-9 && flat.y < 0.0) { -flat } else { flat };
    Some(Frame { origin: frame.origin + world(at), x: flat.extend(0.0), y: flat.perp().extend(0.0), z: DVec3::Z })
}

/// Moves a label by `map` as far as it stays on its run.
pub(super) fn slide(body: &mut AecRecord, document: &Document, map: &DAffine3) -> Option<()> {
    let curve = arch_entity(document, body.reference("curve")?)?;
    let record = curve.native_record().ok()?;
    let (run, to) = (record.body()?, map.transform_point3(on_curve(body, document)?.origin));
    let (frame, path) = (Frame::read(run)?, path(&curve.dxf_name, run)?);
    let to = to - frame.origin;
    let to = DVec3::new(to.dot(frame.x), to.dot(frame.y), to.dot(frame.z));
    let (mut gone, mut best) = (0.0, (f64::INFINITY, 0.0));
    for ends in path.windows(2) {
        let way = ends[1] - ends[0];
        let length = way.length();
        if length > 0.0 {
            let along = ((to - ends[0]).dot(way) / length).clamp(0.0, length);
            let off = to.distance(ends[0] + way * (along / length));
            if off < best.0 {
                best = (off, gone + along);
            }
            gone += length;
        }
    }
    let mut slid = false;
    super::edit::each_value(body, &mut |name, value| {
        if name == "distance" && !slid {
            *value = AecValue::Real(best.1);
            slid = true;
        }
    });
    slid.then_some(())
}

/// The text of the label `body`.
pub(super) fn texts(body: &AecRecord, document: &Document) -> Vec<ProxyText> {
    /// What a label says: the size of the run, the short name of its system.
    const SIZE: i32 = 1;
    const SYSTEM: i32 = 4;
    let read = || {
        let style = object_record(document, body.reference("style")?)?;
        let style = style.body()?;
        let flags = style.integer("flags")?;
        let curve = arch_entity(document, body.reference("curve")?)?.native_record().ok()?;
        let run = curve.body()?;
        let word = |name| style.text(name).unwrap_or_default().trim_start_matches('"').to_string();
        let mut said = Vec::new();
        if flags & SIZE != 0 {
            let (prefix, suffix) = (word("prefix"), word("suffix"));
            said.extend(match section_size(run)? {
                (width, None) => Some(format!("{prefix}{}{}{suffix}", plain_number(width), word("diameter"))),
                (width, Some(height)) => {
                    Some(format!("{prefix}{}{suffix}{}{}{suffix}", plain_number(width), word("separator"), plain_number(height)))
                }
            });
        }
        if flags & SYSTEM != 0 {
            let connector = run.items("connectors").find_map(|connector| connector.reference("system").filter(|s| s.is_valid()))?;
            let system = object_record(document, connector)?;
            said.extend(system.body()?.text("abbreviation").map(str::to_string));
        }
        if said.is_empty() {
            said.extend(style.text("text").map(str::to_string));
        }
        let (frame, sheet) = (on_curve(body, document)?, Sheet::read(document));
        Some(ProxyText {
            position: (frame.origin + frame.y * style.real("offset").unwrap_or(0.0) * sheet.scale).to_array(),
            height: sheet.text * sheet.scale,
            rotation: frame.x.y.atan2(frame.x.x),
            width_factor: 1.0,
            oblique: 0.0,
            text: said.join(" "),
            font: String::new(),
            typeface: None,
            style: ProxyStyle::default(),
            align: [0.5, 0.5],
        })
    };
    read().into_iter().filter(|text| !text.text.trim().is_empty()).collect()
}

/// The diameter of a run, or its width and height.
fn section_size(run: &AecRecord) -> Option<(f64, Option<f64>)> {
    if let Some(diameter) = run.real("diameter").filter(|d| *d > 0.0) {
        return Some((diameter, None));
    }
    let ring = section(segments(run).next()?.object("start_profile")?)?;
    let size = ring.points.iter().fold(DVec2::ZERO, |size, p| size.max(p.abs())) * 2.0;
    Some((size.x, (!ring.round).then_some(size.y)))
}

// ── Sections along guides ───────────────────────────────────────────────────

struct Section {
    /// Around its middle, across and up.
    points: Vec<DVec2>,
    round: bool,
}

/// The outline of a profile about its middle.
fn section(profile: &AecRecord) -> Option<Section> {
    let ring = profile.items("rings").next()?;
    // A circle is one arc that returns to its start, its radius for the bulge.
    if ring.all("vertex_x").count() == 1 {
        let radius = ring.real("bulge").filter(|radius| *radius > 0.0)?;
        let at = |k: usize| DVec2::from_angle(TAU * k as f64 / SIDES as f64) * radius;
        return Some(Section { points: (0..SIDES).map(at).collect(), round: true });
    }
    let mut points = ring_points(ring)?;
    if points.len() > 1 && points.first() == points.last() {
        points.pop();
    }
    let low = points.iter().copied().reduce(DVec2::min)?;
    let high = points.iter().copied().reduce(DVec2::max)?;
    points.iter_mut().for_each(|p| *p -= (low + high) / 2.0);
    (points.len() > 2).then_some(Section { points, round: false })
}

/// A place along a guide, with the way it leads and the way up.
#[derive(Clone, Copy)]
struct Station {
    at: DVec3,
    way: DVec3,
    up: DVec3,
}

/// What a section sweeps along.
enum Guide {
    Straight { start: DVec3, way: DVec3, up: DVec3, length: f64 },
    Arc { center: DVec3, start: DVec3, normal: DVec3, radius: f64, sweep: f64 },
}

impl Guide {
    fn read(record: &AecRecord) -> Option<Self> {
        let point = |name| record.point(name).map(vec3).filter(|p| p.is_finite());
        Some(match record.class_name.as_str() {
            "AecbGeGuideLineSeg3d" => Self::Straight {
                start: point("start")?,
                way: point("direction")?.try_normalize()?,
                up: point("normal")?,
                length: record.real("length")?,
            },
            "AecbGeGuideCircleArc3d" => Self::Arc {
                center: point("center")?,
                start: point("start_direction")?,
                normal: point("normal")?,
                radius: record.real("radius")?,
                sweep: record.real("sweep")?,
            },
            _ => return None,
        })
    }

    fn stations(&self) -> Vec<Station> {
        match *self {
            Self::Straight { start, way, up, length } => {
                [0.0, length].map(|s| Station { at: start + way * s, way, up }).to_vec()
            }
            Self::Arc { center, start, normal, radius, sweep } => {
                let steps = (sweep.abs() / TURN).ceil().clamp(1.0, 500.0);
                let across = normal.cross(start);
                let station = |k: usize| {
                    let (sin, cos) = (sweep * k as f64 / steps).sin_cos();
                    let out = start * cos + across * sin;
                    Station { at: center + out * radius, way: normal.cross(out) * sweep.signum(), up: normal }
                };
                (0..=steps as usize).map(station).collect()
            }
        }
    }
}

/// The pieces of a run or fitting: a straight run has one of its own.
fn segments(record: &AecRecord) -> impl Iterator<Item = &AecRecord> {
    record.items("segments").chain(record.object("segment"))
}

fn guides(record: &AecRecord) -> Vec<Guide> {
    segments(record).flat_map(|segment| segment.items("guides")).filter_map(Guide::read).collect()
}

/// The sections of `record` along their guides, in the axes of `frame`.
fn sweep(body: &mut Body, frame: &Frame, record: &AecRecord) {
    for segment in segments(record) {
        let Some(start) = segment.object("start_profile").and_then(section) else { continue };
        let end = segment.object("end_profile").and_then(section).filter(|end| end.points.len() == start.points.len());
        let stations: Vec<Station> = segment.items("guides").filter_map(Guide::read).flat_map(|guide| guide.stations()).collect();
        let last = stations.len().saturating_sub(1);
        let cut = |name: &str, way: DVec3| segment.point(name).map(vec3).filter(|n| n.dot(way).abs() > 1e-3);
        let ring = |k: usize| -> Vec<DVec3> {
            let Station { at, way, up } = stations[k];
            let side = up.cross(way);
            // Cut square, or where it meets its neighbour along the mitre.
            let plane = if k == 0 { cut("start_cut", way) } else if k == last { cut("end_cut", way) } else { None };
            let share = k as f64 / last as f64;
            let corner = |i: usize| {
                let p = end.as_ref().map_or(start.points[i], |end| start.points[i].lerp(end.points[i], share));
                let p = side * p.x + up * p.y;
                let p = at + plane.map_or(p, |n| p - way * (p.dot(n) / way.dot(n)));
                frame.origin + frame.x * p.x + frame.y * p.y + frame.z * p.z
            };
            (0..start.points.len()).map(corner).collect()
        };
        let rings: Vec<Vec<DVec3>> = if last > 0 { (0..=last).map(ring).collect() } else { continue };
        body.tube(&rings, if start.round { SIDES / 4 } else { 1 });
    }
}

pub(super) fn body(class: &str, record: &AecRecord, document: &Document) -> Option<Body> {
    let frame = Frame::read(record)?;
    let mut body = Body::default();
    if is_fitting(class) {
        let definition = object_record(document, record.reference("fitting_definition")?)?;
        sweep(&mut body, &frame, definition.body()?);
    }
    sweep(&mut body, &frame, record);
    Some(body)
}

// ── Plans ───────────────────────────────────────────────────────────────────

/// A plumbing line in the axes of its object.
fn schematic(run: &AecRecord) -> Option<Vec<[DVec3; 2]>> {
    let ends = |segment: &AecRecord| Some([vec3(segment.point("start")?), vec3(segment.point("end")?)]);
    segments(run).map(ends).collect()
}

/// The lines an object of these kinds shows in plan.
pub(super) fn lines(data: &ToolsetEntity, document: &Document) -> Option<Vec<Line>> {
    let record = data.native_record().ok()?;
    let body = record.body()?;
    let frame = Frame::read(body)?;
    let own = |p: DVec3| (frame.origin + frame.x * p.x + frame.y * p.y + frame.z * p.z).to_array();
    match data.dxf_name.as_str() {
        class if is_solid(class) => {
            let stored = stored_plan(body, frame.origin.z);
            if !stored.is_empty() {
                return Some(stored);
            }
            let edges = self::body(class, body, document)?.edges;
            let ground = |p: DVec3| [p.x, p.y, frame.origin.z];
            let lines = edges.into_iter().filter(|[a, b]| a.truncate().distance(b.truncate()) > 1e-9);
            Some(lines.map(|edge| edge.map(ground).to_vec()).collect())
        }
        "AECB_SCHEMATIC_PIPE" => Some(schematic(body)?.into_iter().map(|ends| ends.map(own).to_vec()).collect()),
        "AECB_WIRE" => {
            let guides = guides(body);
            Some(guides.iter().map(|guide| guide.stations().into_iter().map(|station| own(station.at)).collect()).collect())
        }
        _ => None,
    }
}

/// The plan the record keeps of a run that others cross or that has a symbol
/// at its end, in the coordinates of the drawing.
fn stored_plan(body: &AecRecord, ground: f64) -> Vec<Line> {
    /// Lines, as against the area they cover.
    const LINES: u8 = 2;
    /// Behind something above it.
    const HIDDEN: i32 = 1;
    let mut lines = Vec::new();
    let mut kinds = [0, 0];
    for field in &body.fields {
        match &field.value {
            AecValue::Byte(kind) => kinds = [kinds[1], *kind],
            AecValue::Optional(Some(graphics)) if field.name == "graphics" && kinds[0] == LINES => {
                let Some(data) = graphics.fields.iter().find_map(|field| field.value.as_object()) else { continue };
                let mut line = Line::new();
                for field in &data.fields {
                    match (field.name.as_str(), &field.value) {
                        ("point", AecValue::Point(p)) => line.push([p.x, p.y, ground]),
                        // The flags follow the points of a line; the areas come after all lines.
                        ("flags", AecValue::Long(flags)) => {
                            let line = std::mem::take(&mut line);
                            if flags & HIDDEN == 0 && line.len() > 1 {
                                lines.push(line);
                            }
                        }
                        ("loops", _) => break,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    lines
}
