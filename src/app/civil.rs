//! The civil commands carried out: each [`SurfaceRequest`] of a civil command written into the
//! drawing as native Civil 3D records by the codec's civil writers, as one undo step.

use document::classes::aec::civil as c3d;
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};

use crate::app::OpenCADStudio;
use crate::modules::civil::quick_profile::surface_along;
use crate::modules::surface::command::{civil_class, SurfaceRequest};
use crate::scene::ChangeKind;

mod write;

/// The point name template's counter field.
const COUNTER: &str = "<[Next Counter(CP)]>";

/// The drawing's name template node the point names count in (measured:
/// node 307, its counter 4 after three named points).
const POINT_NAMES: (i32, &str) = (307, "Point - (<[67112990(2449)]>)");

/// The name asked of the COGO point a command is making.
#[derive(Debug, Default)]
pub(crate) enum PointName {
    /// Not asked yet for this point.
    #[default]
    Due,
    Asking,
    Given(Option<String>),
}

/// "`base` n" with n one more than the drawing's objects of class `dxf`.
pub(in crate::app) fn next_name(document: &document::Document, dxf: &str, base: &str) -> String {
    let n = document.entities().filter(|e| civil_class(e) == Some(dxf)).count()
        + document
            .objects
            .values()
            .filter(|o| matches!(o, document::objects::ObjectType::Civil(a) if a.dxf_name == dxf))
            .count();
    format!("{base} {}", n + 1)
}

/// A surface profile of `alignment` for each of `surfaces`, with the
/// elevations read now; one for each part of a surface with holes. A part
/// that already has its profile gets no second one.
fn keep_surface_profiles(doc: &mut document::Document, alignment: Handle, surfaces: &[Handle], layer: Option<&str>) -> Result<(), document::error::DxfError> {
    for surface in surfaces {
        for run in surface_along(doc, alignment, *surface) {
            let there = doc.entities().any(|e| {
                civil_class(e) == Some("AECC_PROFILE")
                    && arch(doc, e.common().handle).is_some_and(|a| {
                        let handles = a.decode().handles;
                        handles.contains(&alignment.value()) && handles.contains(&surface.value()) && a.profile_surface_chain().iter().map(|p| p.point).eq(run.chain.iter().copied())
                    })
            });
            if !there {
                let name = next_name(doc, "AECC_PROFILE", "Profile");
                c3d::add_surface_profile_with_chain(doc, alignment, *surface, &name, 0.0, run.range, &run.chain, layer)?;
            }
        }
    }
    Ok(())
}

/// The most points the codec's writer takes for a sampled profile.
const LONGEST_CHAIN: usize = 100_000;

/// The step the automatic elevations of a profile view are rounded out to,
/// and the room it leaves below and above (as the codec's writer does).
const VIEW_STEP: f64 = 10.0;
const VIEW_ROOM: f64 = 20.0;

/// The elevations of a new view of `alignment` between `stations`, when the
/// ground its profiles draw leaves those their records hold, which the
/// codec's automatic range is made from.
fn ground_elevations(doc: &document::Document, alignment: Handle, stations: Option<(f64, f64)>) -> Option<(f64, f64)> {
    let profiles: Vec<Handle> = arch(doc, alignment)?.typed_handles().iter().map(|r| Handle::new(r.0)).filter(|h| arch(doc, *h).is_some_and(|a| a.dxf_name == "AECC_PROFILE")).collect();
    let (from, to) = stations.unwrap_or((f64::NEG_INFINITY, f64::INFINITY));
    let range = |runs: Vec<Vec<Vector2>>| {
        let shown = runs.into_iter().flatten().filter(|p| (from..=to).contains(&p.x));
        let (lo, hi) = shown.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.y), hi.max(p.y)));
        ((lo / VIEW_STEP).floor() * VIEW_STEP, (hi / VIEW_STEP).ceil() * VIEW_STEP)
    };
    let held = range(profiles.iter().filter_map(|h| arch(doc, *h)).flat_map(|a| a.profile_polylines()).collect());
    let drawn = range(profiles.iter().flat_map(|h| crate::entities::civil::profile_runs(doc, h.value())).collect());
    let (lo, hi) = (held.0.min(drawn.0), held.1.max(drawn.1));
    (lo.is_finite() && hi.is_finite() && (lo, hi) != held).then_some((lo - VIEW_ROOM, hi + VIEW_ROOM))
}

/// The boundary kind of a corridor surface drawn along the corridor's extents (the codec's
/// `EXTENTS`).
const CORRIDOR_EXTENTS: u32 = 0x8000_0002;

/// The Civil 3D record of `handle`.
fn arch(document: &document::Document, handle: Handle) -> Option<&document::classes::ToolsetEntity> {
    match document.get_entity(handle)? {
        EntityType::Extended(x) => match &x.data {
            document::entities::ExtendedEntityData::Civil(a) => Some(a),
            _ => None,
        },
        _ => None,
    }
}

/// The drawing's own network label of class `dxf`: its typed form and its
/// label style (the record's fourth reference). A new label is written in
/// that form: the record's class run and settings come from a label the
/// application saved, not from values made up here.
fn network_label_form(document: &document::Document, dxf: &str) -> Option<(c3d::NetworkPartLabel, Handle)> {
    document.entities().find_map(|e| match e {
        EntityType::Extended(x) => match &x.data {
            document::entities::ExtendedEntityData::Civil(a) if a.dxf_name == dxf => {
                let label = a.network_part_label()?;
                let style = a.typed_handles().get(3).map(|r| r.0).filter(|h| *h != 0)?;
                Some((label, Handle::new(style)))
            }
            _ => None,
        },
        _ => None,
    })
}

/// The refusal for a network label of class `dxf` the drawing has no form of.
fn no_label_form(dxf: &str) -> String {
    crate::tf!("The drawing has no {} to carry the new label's form and style.", dxf).into_owned()
}

/// The newest profile of `alignment`.
fn newest_profile(document: &document::Document, alignment: Handle) -> Option<Handle> {
    arch(document, alignment)?
        .typed_handles()
        .iter()
        .rev()
        .map(|r| Handle::new(r.0))
        .find(|h| arch(document, *h).is_some_and(|a| a.dxf_name == "AECC_PROFILE"))
}

/// The bounded reads' decoded values (stage S03b, `entity.get@1` and
/// `entity.page@1`). Host-side read helpers over the resident document, so
/// they are gated out of the web build with the reads that call them.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod civil_reads {
    use document::Handle;
    use serde_json::{json, Value};

    use super::{arch, c3d, newest_profile};

    /// A surface's name: the reader's, else the first text after the two
    /// leading empty ones (the shell of a surface keeps no definitions) —
    /// the same decode the surface list (`app::commands::surfaces`) serves
    /// its list from.
    fn surface_name(data: &document::classes::ToolsetEntity) -> String {
        data.surface_name()
            .or_else(|| data.decode().strings.get(2).filter(|s| !s.is_empty()).cloned())
            .unwrap_or_default()
    }

    /// The handle of a civil object as the reads serve it: hexadecimal text
    /// without a prefix, `null` when there is none (the form
    /// `optional_handle` in `objects_query` serves the dictionary objects).
    fn handle_value(handle: Option<u64>) -> Value {
        handle
            .map(|h| json!(format!("{h:X}")))
            .unwrap_or(Value::Null)
    }

    /// The decoded `/civil` values one bounded-read item asks for: one JSON
    /// value per requested path, in the order asked, `null` where the
    /// record carries none. The paths are the `/civil` entries of the
    /// kind's catalog (`plugin::kinds`); the values are plain numbers,
    /// texts, booleans and small arrays and objects of those — no entity,
    /// no mesh. The decodes a kind shares across its paths (the point
    /// database, the surface triangulation) run once per item. Pure read.
    pub(crate) fn civil_values(
        document: &document::Document,
        handle: Handle,
        kind_id: &str,
        paths: &[String],
    ) -> Vec<Value> {
        match kind_id {
            // The surface kind decodes its triangulation once for the item.
            "tin_surface" => {
                let data = arch(document, handle);
                let stats = data
                    .and_then(|_| crate::entities::civil::current_tin(document, handle))
                    .and_then(|surface| crate::app::civil_query::surface_stats(&surface));
                // The surface's name (S05a): a field the catalog lists and
                // `entity.create@1` writes, decoded from the record the way
                // the surface list (`app::commands::surfaces`) reads it. A
                // surface without a readable name answers `null`.
                let name = data.map(surface_name);
                paths
                    .iter()
                    .map(|path| match (path.as_str(), &name) {
                        ("/civil/name", Some(text)) if !text.is_empty() => json!(text),
                        _ => surface_civil_value(&stats, path),
                    })
                    .collect()
            }
            // The COGO point kind decodes the point database once for the item.
            "cogo_point" => {
                let number = arch(document, handle).and_then(|data| data.cogo_point_number());
                let point = number.and_then(|number| {
                    c3d::cogo_points(document)
                        .into_iter()
                        .find(|point| point.number == number)
                });
                paths
                    .iter()
                    .map(|path| cogo_civil_value(number, point.as_ref(), path))
                    .collect()
            }
            _ => paths
                .iter()
                .map(|path| civil_value(document, handle, kind_id, path))
                .collect(),
        }
    }

    /// The decoded value of one `/civil` path of the alignment and point
    /// group kinds. A kind this helper does not know answers `null` (the
    /// caller has already checked the kind against the registry).
    fn civil_value(
        document: &document::Document,
        handle: Handle,
        kind_id: &str,
        path: &str,
    ) -> Value {
        match kind_id {
            "alignment" => alignment_civil_value(document, handle, path),
            "point_group" => {
                document
                    .objects
                    .get(&handle)
                    .map_or(Value::Null, |object| match object {
                        document::objects::ObjectType::Civil(record) => {
                            crate::app::objects_query::point_group_civil_value(record, path)
                        }
                        _ => Value::Null,
                    })
            }
            _ => Value::Null,
        }
    }

    /// The alignment kind's decoded values: the parameters the catalog
    /// lists under `/civil`, in their decoded forms (design speeds stay out
    /// of the first version).
    fn alignment_civil_value(document: &document::Document, handle: Handle, path: &str) -> Value {
        let Some(data) = arch(document, handle) else {
            return Value::Null;
        };
        match path {
            "/civil/start_station" => data
                .alignment_start_station()
                .map(|station| json!(station))
                .unwrap_or(Value::Null),
            "/civil/station_equations" => {
                serde_json::to_value(data.alignment_station_equations()).unwrap_or(Value::Null)
            }
            "/civil/elements" => data
                .alignment_elements()
                .map(|elements| serde_json::to_value(elements).unwrap_or(Value::Null))
                .unwrap_or(Value::Null),
            "/civil/pieces" => json!(data
                .alignment_pieces()
                .into_iter()
                .map(|(piece, points)| json!({ "piece": piece, "points": points }))
                .collect::<Vec<_>>()),
            "/civil/pieces_with_curvature" => json!(data
                .alignment_pieces_with_curvature()
                .into_iter()
                .map(|(piece, curvature, points)| json!({
                    "piece": piece, "curvature": curvature, "points": points,
                }))
                .collect::<Vec<_>>()),
            "/civil/geometry_points" => {
                serde_json::to_value(data.alignment_geometry_points()).unwrap_or(Value::Null)
            }
            "/civil/newest_profile" => {
                handle_value(newest_profile(document, handle).map(|h| h.value()))
            }
            "/civil/offset_parent" => handle_value(data.alignment_offset_parent()),
            _ => Value::Null,
        }
    }

    /// The surface kind's decoded values: the elevation bounds and counts
    /// of the drawn triangulation, the way `civil_surface_stats` serves
    /// them. A surface that keeps no readable triangulation answers `null`
    /// on all five.
    fn surface_civil_value(stats: &Option<(f64, f64, usize, usize, usize)>, path: &str) -> Value {
        match (path, stats) {
            ("/civil/elevation_min", Some((min, _, _, _, _))) => json!(min),
            ("/civil/elevation_max", Some((_, max, _, _, _))) => json!(max),
            ("/civil/vertices", Some((_, _, vertices, _, _))) => json!(vertices),
            ("/civil/triangles", Some((_, _, _, triangles, _))) => json!(triangles),
            ("/civil/visible_triangles", Some((_, _, _, _, visible))) => json!(visible),
            _ => Value::Null,
        }
    }

    /// The COGO point kind's decoded values: the point's number from its
    /// arch record, name, description and position from the drawing's point
    /// database — the same source `automation`'s entity class map serves. A
    /// point without a database entry (or elevation) answers `null` there.
    fn cogo_civil_value(number: Option<u32>, point: Option<&c3d::CogoPoint>, path: &str) -> Value {
        let Some(number) = number else {
            return Value::Null;
        };
        match (path, point) {
            ("/civil/number", _) => json!(number),
            ("/civil/name", Some(point)) => {
                point.name.clone().map(Value::String).unwrap_or(Value::Null)
            }
            ("/civil/description", Some(point)) => point
                .description
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
            // Easting, northing, elevation; a point without an elevation
            // reports none (the `NO_ELEVATION` sentinel the database stores).
            ("/civil/position", Some(point)) => {
                let z = (point.position.z > c3d::NO_ELEVATION * 0.5).then_some(point.position.z);
                json!([point.position.x, point.position.y, z])
            }
            _ => Value::Null,
        }
    }
}

/// Whether `data` is a TIN surface nothing was added to yet.
fn is_empty_surface(data: &document::classes::ToolsetEntity) -> bool {
    data.dxf_name == "AECC_TIN_SURFACE"
        && data.tin_definitions().is_none_or(|(definitions, _)| definitions.is_empty())
        && data.tin_snapshot().is_none()
        && data.tin_surface().is_none_or(|t| t.triangles.is_empty())
        // No name: the record's definitions are there but do not read.
        && data.surface_name().is_some()
}

/// Whether a surface of `definitions` can be built again from the drawing. One
/// that takes its geometry from outside it (a point file, an import), with no
/// snapshot after it, would lose those triangles.
fn rebuilds_whole(definitions: &[c3d::TinDefinition]) -> bool {
    use c3d::TinOperation as Op;
    let after = definitions.iter().rposition(|d| matches!(d.operation, Op::Kind40(_))).map_or(0, |k| k + 1);
    definitions[after..].iter().all(|d| {
        matches!(
            d.operation,
            Op::AddPoints(_) | Op::PointGroup | Op::Breaklines(..) | Op::Contours(_) | Op::Boundary { .. } | Op::AddVertex(_) | Op::DeleteVertex(_)
                | Op::MoveVertex { .. } | Op::VertexElevation(_) | Op::SwapEdge(_) | Op::AddLine(..) | Op::DeleteLine(_) | Op::Raise(_) | Op::PasteSurface
                | Op::DrawingObjects { .. }
        )
    })
}

/// The newest TIN surface nothing was added to: it draws nothing to pick.
fn newest_empty_surface(document: &document::Document) -> Option<Handle> {
    document
        .entities()
        .map(|e| e.common().handle)
        .filter(|h| arch(document, *h).is_some_and(is_empty_surface))
        .max_by_key(|h| h.value())
}

/// The drawing's last site.
pub(in crate::app) fn last_site(document: &document::Document) -> Option<Handle> {
    document
        .entities()
        .filter_map(|e| match e {
            EntityType::Extended(x) => match &x.data {
                document::entities::ExtendedEntityData::Civil(a)
                    if a.dxf_name == "AECC_PARCEL" && a.face_name().is_some() && a.parcel_site().is_none() =>
                {
                    Some(x.common.handle)
                }
                _ => None,
            },
            _ => None,
        })
        .last()
}

/// `add` on `site`; on a new site named `site_name` when there is none or when the member
/// cannot join it (a site the codec does not write, or a member that would cross another).
pub(in crate::app) fn add_on_site(
    doc: &mut document::Document,
    site: &mut Option<Handle>,
    site_name: &str,
    mut add: impl FnMut(&mut document::Document, Handle) -> Result<Handle, document::error::DxfError>,
) -> Result<Handle, document::error::DxfError> {
    if let Some(s) = *site {
        if let Ok(h) = add(doc, s) {
            return Ok(h);
        }
    }
    let s = c3d::add_site(doc, site_name, "")?;
    *site = Some(s);
    add(doc, s)
}

/// The vertices (x, y, elevation) of a line or polyline with the bulge of the segment that
/// starts at each, the first again at the end of a closed one.
pub(in crate::app) fn vertices(entity: &EntityType) -> Result<Vec<(Vector3, f64)>, String> {
    let (mut points, closed): (Vec<(Vector3, f64)>, bool) = match entity {
        EntityType::Line(l) => (vec![(l.start, 0.0), (l.end, 0.0)], false),
        EntityType::Arc(a) => {
            // Counterclockwise from the start angle to the end angle.
            let mut sweep = a.end_angle - a.start_angle;
            while sweep <= 0.0 {
                sweep += std::f64::consts::TAU;
            }
            let at = |t: f64| Vector3::new(a.center.x + a.radius * t.cos(), a.center.y + a.radius * t.sin(), a.center.z);
            let bulge = if a.normal.z < 0.0 { -(sweep / 4.0).tan() } else { (sweep / 4.0).tan() };
            let (s, e) = if a.normal.z < 0.0 { (Vector3::new(-at(a.start_angle).x, at(a.start_angle).y, 0.0), Vector3::new(-at(a.end_angle).x, at(a.end_angle).y, 0.0)) } else { (at(a.start_angle), at(a.end_angle)) };
            (vec![(s, bulge), (e, 0.0)], false)
        }
        EntityType::LwPolyline(p) => {
            if p.normal.z < 0.0 {
                return Err(crate::t!("The polyline is not in the XY plane.").into_owned());
            }
            let at = |v: &document::entities::LwVertex| Vector3::new(v.location.x, v.location.y, p.elevation);
            (p.vertices.iter().map(|v| (at(v), v.bulge)).collect(), p.is_closed)
        }
        EntityType::Polyline2D(p) => {
            let z = p.elevation;
            (p.vertices.iter().map(|v| (Vector3::new(v.location.x, v.location.y, z), v.bulge)).collect(), p.is_closed())
        }
        EntityType::Polyline3D(p) => (p.vertices.iter().map(|v| (v.position, 0.0)).collect(), p.is_closed()),
        _ => return Err(crate::t!("Select a line or polyline.").into_owned()),
    };
    points.dedup_by(|a, b| a.0.x == b.0.x && a.0.y == b.0.y);
    if closed && points.len() > 2 {
        points.push((points[0].0, 0.0));
    } else if let Some(last) = points.last_mut() {
        // An open polyline's last bulge belongs to no segment.
        last.1 = 0.0;
    }
    if points.len() < 2 {
        return Err(crate::t!("The polyline has no length.").into_owned());
    }
    Ok(points)
}

/// A feature line's own points (without the nodes other members' crossings put on it), as
/// the codec takes them back.
fn feature_line_vertices(document: &document::Document, line: Handle) -> Option<Vec<c3d::FeatureLineVertex>> {
    let data = arch(document, line)?;
    let container = data.feature_line_container()?;
    let document::objects::ObjectType::Civil(o) = document.objects.get(&Handle::new(container))? else { return None };
    // A siteless line's own container lists no members.
    let members = o.site_members();
    let topology = o.topology()?;
    let index = match crate::entities::civil::feature_line_edge_at(data, &topology) {
        Some(index) => index,
        None => members.iter().position(|h| *h == line.value()).or_else(|| members.is_empty().then_some(0))?,
    };
    let mut run = topology.edges.get(index)?.clone();
    // A closed edge repeats its first point last.
    if topology.edge_flags.get(index).is_some_and(|f| f & 1 != 0) {
        run.pop();
    }
    Some(
        run.iter()
            .filter(|v| v.flags & (0x400 | 2) != 0x400 || v.is_elevation_point())
            .map(|v| c3d::FeatureLineVertex { point: Vector3::new(v.point.x, v.point.y, v.z), bulge: v.bulge, elevation_point: v.is_elevation_point() })
            .collect(),
    )
}

/// A profile through `pvis` as fixed entities: a fixed tangent between curves and a fixed
/// symmetric parabola through its start, its middle and its end at each inner PVI whose
/// curve `length` (from the grade change) is positive.
fn fixed_profile(pvis: &[Vector2], length: impl Fn(f64) -> f64) -> Result<Vec<c3d::ProfileEntity>, String> {
    let grade = |a: Vector2, b: Vector2| (b.y - a.y) / (b.x - a.x);
    let mut out = Vec::new();
    let mut at = pvis[0];
    let tangent = |out: &mut Vec<c3d::ProfileEntity>, start: Vector2, end: Vector2| {
        if end.x > start.x {
            out.push(c3d::ProfileEntity::Tangent { start, end });
        }
    };
    for k in 1..pvis.len() - 1 {
        let (p, g1, g2) = (pvis[k], grade(pvis[k - 1], pvis[k]), grade(pvis[k], pvis[k + 1]));
        let l = length((g2 - g1).abs());
        if l.is_nan() || l <= 0.0 || g1 == g2 {
            tangent(&mut out, at, p);
            at = p;
            continue;
        }
        let (start, end) = (Vector2::new(p.x - l / 2.0, p.y - g1 * l / 2.0), Vector2::new(p.x + l / 2.0, p.y + g2 * l / 2.0));
        if start.x < at.x - 1e-9 || end.x > pvis[k + 1].x + 1e-9 {
            return Err(crate::t!("The vertical curves overlap or pass the PVIs beside them.").into_owned());
        }
        tangent(&mut out, at, start);
        // A symmetric parabola passes (g2 - g1) L / 8 off its PVI.
        out.push(c3d::ProfileEntity::ParabolaThreePoints { start, middle: Vector2::new(p.x, p.y + (g2 - g1) * l / 8.0), end });
        at = end;
    }
    tangent(&mut out, at, pvis[pvis.len() - 1]);
    Ok(out)
}

/// Distance from `p` to the segment `(a, b)`.
fn segment_distance(p: Vector2, (a, b): (Vector2, Vector2)) -> f64 {
    let d = b - a;
    let t = ((p - a).dot(&d) / d.dot(&d)).clamp(0.0, 1.0);
    p.distance(&(a + d * t))
}

/// The curve elements of `alignment` in station order: id, start and end station, and
/// whether the curve turns left.
fn alignment_curves(a: &document::classes::ToolsetEntity) -> Option<Vec<(i16, f64, f64, bool)>> {
    let elements = a.alignment_elements()?;
    let pieces = a.alignment_pieces();
    let start = a.alignment_start_station().unwrap_or(0.0);
    let mut out = Vec::new();
    let (mut used, mut from) = (0, 0.0);
    let mut at = elements.iter().find(|e| e.previous == 0);
    while let Some(e) = at {
        // A spiral-curve-spiral solves into three pieces, every other element into one.
        let n = if matches!(e.kind, c3d::AlignmentElementKind::FreeSpiralCurveSpiral { .. }) { 3 } else { 1 };
        let own = pieces.get(used..used + n)?;
        used += n;
        let points: Vec<Vector2> = own.iter().flat_map(|(_, p)| p.iter().copied()).collect();
        let length: f64 = own.iter().map(|(_, p)| p.windows(2).map(|w| w[0].distance(&w[1])).sum::<f64>()).sum();
        if !matches!(e.kind, c3d::AlignmentElementKind::FixedLine { .. }) && points.len() >= 3 {
            let (d0, d1) = (points[1] - points[0], points[points.len() - 1] - points[points.len() - 2]);
            out.push((e.id, start + from, start + from + length, d0.x * d1.y - d0.y * d1.x > 0.0));
        }
        from += length;
        (out.len() <= elements.len() && used <= pieces.len()).then_some(())?;
        at = (e.next != 0).then(|| elements.iter().find(|x| x.id == e.next)).flatten();
    }
    Some(out)
}

/// The drawing's first object of class `dxf` (a class the styles and other records live in).
fn first_object_of(document: &document::Document, dxf: &str) -> Option<Handle> {
    document.objects.values().find_map(|o| match o {
        document::objects::ObjectType::Civil(a) if a.dxf_name == dxf => Some(a.handle),
        _ => None,
    })
}

/// The styles and site face a drawing's survey figure names: the display style and figure
/// style records its handle stream keeps, and the parcel face the figure sits on.
fn survey_figure_context(document: &document::Document, donor: Handle) -> Option<(Handle, Handle, Handle)> {
    let (mut display, mut style, mut face) = (None, None, None);
    for r in arch(document, donor)?.typed_handles() {
        if r.0 == 0 {
            continue;
        }
        let h = Handle::new(r.0);
        let dxf = match document.objects.get(&h) {
            Some(document::objects::ObjectType::Civil(o)) => Some(o.dxf_name.as_str()),
            _ => None,
        };
        match dxf {
            Some("AECC_FEATURE_STYLE") if display.is_none() => display = Some(h),
            Some("AECC_SVFIGURE_STYLE") if style.is_none() => style = Some(h),
            _ => {
                if face.is_none()
                    && matches!(document.get_entity(h), Some(EntityType::Extended(x)) if matches!(&x.data, document::entities::ExtendedEntityData::Civil(a) if a.dxf_name == "AECC_PARCEL"))
                {
                    face = Some(h);
                }
            }
        }
    }
    Some((display?, style?, face?))
}

/// What a new survey figure takes from the drawing's survey database: the display style,
/// figure style and site face of the drawing's survey figure, and its survey site.
pub(in crate::app) struct SurveyDatabase {
    pub display: Handle,
    pub style: Handle,
    pub face: Handle,
    pub site: String,
}

/// The drawing's survey database, as a new survey figure joins it: its record carries the
/// context of the drawing's straight-2D survey figure, styles and site face included (the
/// writer refuses a drawing that has none, and none is invented).
pub(in crate::app) fn survey_database(doc: &document::Document) -> Result<SurveyDatabase, String> {
    let donor = doc
        .entities()
        .find_map(|e| match e {
            EntityType::Extended(x) if matches!(&x.data, document::entities::ExtendedEntityData::Civil(a) if a.dxf_name == "AECC_SVFIGURE") => Some(x.common.handle),
            _ => None,
        })
        .ok_or_else(|| crate::t!("The drawing has no survey figure to carry its survey database; open or import a drawing with one first.").into_owned())?;
    let (display, style, face) = survey_figure_context(doc, donor)
        .ok_or_else(|| crate::t!("The drawing's survey figure does not name its display style, figure style and site face.").into_owned())?;
    let site = arch(doc, donor)
        .and_then(|a| a.decode().strings.get(4).cloned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Site 1".to_owned());
    Ok(SurveyDatabase { display, style, face, site })
}

/// A label collector style of the drawing, the first two; written like the application's
/// own when the drawing carries fewer (the two every segment label keeps).
fn collector_styles(doc: &mut document::Document) -> Result<(Handle, Handle), document::error::DxfError> {
    let mut found: Vec<Handle> = doc
        .objects
        .values()
        .filter_map(|o| match o {
            document::objects::ObjectType::Civil(a) if a.dxf_name == "AECC_LABEL_COLLECTOR_STYLE" => Some(a.handle),
            _ => None,
        })
        .take(2)
        .collect();
    while found.len() < 2 {
        let k = found.len() + 1;
        found.push(c3d::add_point_label_style(doc, &format!("Label Style {k}"), |_| {})?);
    }
    Ok((found[0], found[1]))
}

/// An alignment label group over `start`..`start + length`: the begin and end marks around a
/// label at each increment (a minor group's major marks sit `2 × increment` apart), or one
/// label per geometry point of the alignment's first solved run.
fn alignment_label_group(
    kind: c3d::AlignmentLabelGroupKind,
    start: f64,
    length: f64,
    increment: f64,
    a: &document::classes::ToolsetEntity,
) -> Option<c3d::AlignmentLabelGroup> {
    use c3d::AlignmentLabelGroupKind as Kind;
    let mut group = c3d::AlignmentLabelGroup {
        kind,
        labels: Vec::new(),
        words: (69, 1),
        doubles: [0.0, 0.0, 0.0, 1.0 / 12.0, 1.0 / 6.0],
        range: (7, 0.0, 0.0),
        increment: None,
        point_kinds: Vec::new(),
        guid: [0; 16],
    };
    match kind {
        Kind::Station => {
            if length <= 0.0 {
                return None;
            }
            let major = |v: f64| vec![(0x0200_D61F, c3d::LabelKeyValue::Double(v))];
            // The begin mark, a label at each increment inside, the end mark.
            group.labels.push(c3d::AlignmentGroupLabel { keys: vec![(0x0300_D622, c3d::LabelKeyValue::Byte(1))].into_iter().chain(major(increment)).collect(), ids: Vec::new(), overrides: Vec::new() });
            let mut s = start + increment;
            while s < start + length - 1e-9 {
                group.labels.push(c3d::AlignmentGroupLabel { keys: major(increment).into_iter().chain(vec![(0x0200_D020, c3d::LabelKeyValue::Double(s))]).collect(), ids: Vec::new(), overrides: Vec::new() });
                s += increment;
            }
            group.labels.push(c3d::AlignmentGroupLabel { keys: major(increment).into_iter().chain(vec![(0x0300_D623, c3d::LabelKeyValue::Byte(1))]).collect(), ids: Vec::new(), overrides: Vec::new() });
            group.increment = Some(increment);
        }
        Kind::MinorStation => {
            if length <= 0.0 {
                return None;
            }
            let keys = |s: f64| {
                vec![
                    (0x0200_D61F, c3d::LabelKeyValue::Double(2.0 * increment)),
                    (0x0200_D620, c3d::LabelKeyValue::Double(increment)),
                    (0x0200_D020, c3d::LabelKeyValue::Double(s)),
                ]
            };
            let mut s = start;
            while s < start + length - 1e-9 {
                group.labels.push(c3d::AlignmentGroupLabel { keys: keys(s), ids: Vec::new(), overrides: Vec::new() });
                s += increment;
            }
            group.increment = Some(increment);
        }
        Kind::GeomPoint => {
            // One label per geometry point: the begin and end named, the points between
            // carried as curve points (the corpus's own begin/end/curve-point properties).
            for (k, p) in a.alignment_geometry_points().into_iter().enumerate() {
                let (property, mark) = match p.name {
                    "BP" => (0x0200_D004, 0.0),
                    "EP" => (0x0200_D005, 1.0),
                    _ => (0x0400_D052, 1.0),
                };
                group.labels.push(c3d::AlignmentGroupLabel {
                    keys: vec![
                        (0x0200_D61D, c3d::LabelKeyValue::Double(mark)),
                        (0x0100_D068, c3d::LabelKeyValue::Long(property)),
                        (0x0100_D61E, c3d::LabelKeyValue::Long(k as u32 + 1)),
                    ],
                    ids: Vec::new(),
                    overrides: Vec::new(),
                });
            }
            group.point_kinds = (1..=13).map(|k| 0x100 | k).collect();
        }
        // The codec creates these from a recorded class run or record, which
        // ADDALIGNMENTLABELGROUP does not offer.
        Kind::StaEqu | Kind::DesignSpeed | Kind::SuperElevation | Kind::VerticalGeomPoint | Kind::Cant => return None,
    }
    (!group.labels.is_empty()).then_some(group)
}

/// The corridor's name, or its handle.
fn corridor_name(doc: &document::Document, h: Handle) -> String {
    arch(doc, h).and_then(crate::entities::corridor::name).unwrap_or_else(|| format!("{:X}", h.value()))
}

impl OpenCADStudio {
    pub(super) fn civil(&mut self, i: usize, req: &SurfaceRequest) -> Result<String, String> {
        let name = req.command;
        if name == "REBUILDCORRIDOR" {
            // Nothing is written: no undo step, and the drawing stays unmodified.
            return self.rebuild_corridors(i, &req.objects[0]);
        }
        let mut changes: Vec<(Handle, ChangeKind)> = Vec::new();
        let message = match name {
            "CREATEPOINTS" => self.create_points(i, req, &mut changes)?,
            "CREATEPOINTLABELSTYLE" => self.create_point_label_style(i, req, &mut changes)?,
            "CREATEALIGNMENT" => self.create_alignment(i, req, &mut changes)?,
            "CREATEOFFSETALIGNMENT" => self.create_offset_alignment(i, req, &mut changes)?,
            "ADDDESIGNSPEEDS" | "ADDSTATIONEQUATIONS" => self.add_station_values(i, req, &mut changes)?,
            "ADDSUPERELEVATION" => self.add_superelevation(i, req, &mut changes)?,
            "-CREATESURFACE" => self.create_surface(i, req, &mut changes)?,
            "ADDSURFACEBREAKLINES" | "ADDSURFACEBOUNDARIES" => self.add_surface_lines(i, req, &mut changes)?,
            "CREATEPROFILE" => self.create_profile(i, req, &mut changes)?,
            "SURFACEINTERSECT" => self.intersect_surfaces(i, req, &mut changes)?,
            "SURFACETIE" => self.tie_surface(i, req, &mut changes)?,
            "CREATESURFACEPROFILE" => self.create_surface_profile(i, req, &mut changes)?,
            "CREATEOFFSETPROFILE" => self.create_offset_profile(i, req, &mut changes)?,
            "CREATEPROFILEVIEW" => self.create_profile_view(i, req)?,
            "CREATEFEATURELINE" => self.create_feature_line(i, req, &mut changes)?,
            "EDITPROFILEGEOMETRY" => self.edit_profile_geometry(i, req, &mut changes)?,
            "EDITALIGNMENTGEOMETRY" => self.edit_alignment_geometry(i, req, &mut changes)?,
            "EDITFEATURELINE" => self.edit_feature_line(i, req)?,
            "CREATEFEATURELINES" => {
                self.start_feature_lines_from_objects(&req.objects[0])?;
                return Ok(String::new());
            }
            "CREATEPARCELFROMOBJECTS" => {
                self.start_parcel_from_objects(&req.objects[0], &req.picks[0])?;
                return Ok(String::new());
            }
            "CREATEPARCELROW" => {
                self.start_parcel_row(&req.objects[0]);
                return Ok(String::new());
            }
            "CREATEPARCEL" => self.create_parcel(i, req)?,
            "CREATEASSEMBLY" => self.create_assembly(i, req)?,
            "CREATECORRIDOR" => self.create_corridor(i, req, &mut changes)?,
            "CREATESAMPLELINES" => self.create_sample_lines(i, req, &mut changes)?,
            "CREATESECTIONVIEWS" => self.create_section_views(i, req, &mut changes)?,
            "CREATEINTERSECTION" => self.create_intersection(i, req)?,
            "CREATECURBRETURN" => self.create_curb_return(i, req, &mut changes)?,
            "CREATEPIPENETWORK" => self.create_pipe_network(i, req)?,
            "CREATEPRESSURENETWORK" => self.create_pressure_network(i, req)?,
            "ADDPRESSUREPART" => self.add_pressure_part(i, req, &mut changes)?,
            "ADDNETWORKPARTPLANLABEL" => self.add_network_plan_labels(i, req, &mut changes)?,
            "ADDSPANNINGPIPEPLANLABEL" => self.add_spanning_pipe_label(i, req, &mut changes)?,
            "ADDNETWORKPARTPROFLABEL" => self.add_network_profile_labels(i, req, &mut changes)?,
            "CREATESITE" => self.create_site(i, req, &mut changes)?,
            "CREATESURVEYFIGURE" => self.create_survey_figures(i, req, &mut changes)?,
            "CREATEMASSHAULLINE" => self.create_mass_haul_line(i, req, &mut changes)?,
            "ADDALIGNMENTLABELGROUP" => self.add_alignment_label_group(i, req, &mut changes)?,
            "ADDPROFILELABELGROUP" => self.add_profile_label_group(i, req, &mut changes)?,
            "ADDSECTIONBAND" => self.add_section_band(i, req, &mut changes)?,
            "ADDSEGMENTLABEL" => self.add_segment_label(i, req, &mut changes)?,
            "ADDPARCELSEGMENTLABEL" => self.add_parcel_segment_label(i, req, &mut changes)?,
            _ => return Err(crate::t!("Unknown civil command.").into_owned()),
        };
        let Some(message) = message else {
            return Ok(String::new());
        };
        self.tabs[i].dirty = true;
        if changes.is_empty() {
            self.tabs[i].scene.bump_geometry();
        } else {
            self.tabs[i].scene.bump_entities(&changes);
        }
        Ok(message)
    }

    /// What a rebuild did to the corridor `h` of drawing `i`, to tell the user.
    pub(super) fn rebuild_report(&self, i: usize, h: Handle, outcome: &crate::entities::corridor::Outcome) -> String {
        use crate::entities::corridor::{Note, Outcome};
        let name = corridor_name(&self.tabs[i].scene.session.document, h);
        let mut lines = Vec::new();
        let notes = match outcome {
            Outcome::Rebuilt { sections, notes, left } => {
                lines.push(crate::tf!("Corridor {} rebuilt with {} section(s).", name, sections).into_owned());
                lines.extend(left.iter().map(|s| format!("  {}", crate::tf!("Its surface {} keeps the triangles the drawing holds: its boundary or an edit of it is not followed.", s))));
                notes.as_slice()
            }
            Outcome::KeptBuilt { notes } => {
                lines.push(crate::tf!("Corridor {} keeps the sections the drawing holds: rebuilding it here would lose some of them.", name).into_owned());
                notes.as_slice()
            }
            Outcome::KeptLast { .. } => {
                let scene = &self.tabs[i].scene;
                let gone = crate::entities::corridor_gone::gone_known(&scene.session.document, h, &scene.civil_follow.names);
                let gone: Vec<String> = gone.iter().map(super::commands::corridor_panels::gone_name).collect();
                lines.push(super::commands::corridor_panels::gone_said(&name, &gone).into_owned());
                &[]
            }
        };
        let doc = &self.tabs[i].scene.session.document;
        let region = |b: usize, r: usize| {
            let definition = crate::entities::corridor_edit::definition(doc, h);
            let named = definition.as_ref().and_then(|d| d.baselines.get(b)?.regions.get(r).map(|x| x.name.clone()));
            named.filter(|n| !n.is_empty()).unwrap_or_else(|| format!("{}", r + 1))
        };
        let part = |p: u64| arch(doc, Handle::new(p)).and_then(crate::entities::corridor::name).unwrap_or_else(|| format!("{p:X}"));
        let mut said: Vec<std::borrow::Cow<'static, str>> = Vec::new();
        for note in notes {
            let text = match *note {
                Note::Crossfall(b, r, p, Some(line)) => crate::tf!("Region {}, {}: string {} does not reach every section; there the strip keeps the assembly's own slope.", region(b, r), part(p), super::commands::corridor_panels::string_name(doc, line)),
                Note::Crossfall(b, r, p, None) => crate::tf!("Region {}, {}: its two strings come too near each other to give a slope at some sections; there the strip keeps the assembly's own slope.", region(b, r), part(p)),
                Note::CrossfallUnused(b, r, p) => crate::tf!("Region {}, {}: it takes no crossfall from two strings, as it is not a lane or strip that the rule can carry.", region(b, r), part(p)),
                Note::Targets(..) => crate::t!("Some of its targets are not followed: those subassemblies keep the assembly's widths and slopes."),
                Note::Short(..) => crate::t!("A line its targets follow is not at every section: the others keep the assembly's shape."),
                Note::Superelevation(..) => crate::t!("Its superelevation is not applied to some subassemblies."),
                Note::CriticalStations(_) => crate::t!("The stations of its superelevation cannot be read."),
                Note::ProfileCurve(_) => crate::t!("A vertical curve of its profile is followed by points."),
            };
            if !said.contains(&text) {
                said.push(text);
            }
        }
        lines.extend(said.into_iter().map(|t| format!("  {t}")));
        lines.join("\n")
    }

    /// Rebuilds `picked` corridors, or all of them when none is picked (one not built yet draws
    /// nothing to pick), and draws the result; the drawing's records do not change.
    pub(super) fn rebuild_corridors(&mut self, i: usize, picked: &[Handle]) -> Result<String, String> {
        use crate::entities::corridor::{rebuild_drawn, Outcome};
        let doc = &self.tabs[i].scene.session.document;
        let corridors: Vec<Handle> = if picked.is_empty() {
            let is_corridor = |h: &Handle| arch(doc, *h).is_some_and(|a| a.dxf_name == "AECC_CORRIDOR");
            doc.entities().map(|e| e.common().handle).filter(is_corridor).collect()
        } else {
            picked.to_vec()
        };
        if corridors.is_empty() {
            return Err(crate::t!("There are no corridors in the current drawing.").into_owned());
        }
        let mut lines = Vec::new();
        let mut redraw = Vec::new();
        for h in corridors {
            match rebuild_drawn(&self.tabs[i].scene.session.rebuilds, doc, h) {
                Ok(outcome) => {
                    lines.push(self.rebuild_report(i, h, &outcome));
                    if matches!(outcome, Outcome::Rebuilt { .. }) {
                        redraw.push((h, ChangeKind::Modified));
                    }
                }
                Err(e) => lines.push(crate::tf!("Corridor {} was not rebuilt: {}.", corridor_name(doc, h), e.to_string()).into_owned()),
            }
        }
        // The surfaces they make are drawn again with them.
        let surfaces: Vec<Handle> = redraw.iter().filter_map(|(h, _)| arch(doc, *h)).flat_map(crate::entities::corridor::surfaces).collect();
        redraw.extend(surfaces.into_iter().map(|h| (h, ChangeKind::Modified)));
        if !redraw.is_empty() {
            self.tabs[i].scene.bump_entities(&redraw);
        }
        Ok(lines.join("\n"))
    }

    /// A COGO point command at a field of the point it makes, with the
    /// drawing's point creation settings: Prompt For Point Names Manual asks
    /// the name before the point's first field; a description or elevation
    /// the settings do not leave to the user is answered for it (automatic:
    /// the default, none: none — measured: the commands then ask only the
    /// location and the values the object gives). `None` when the field is
    /// the user's to answer.
    pub(in crate::app) fn answer_point_field(&mut self, quiet: bool) -> Option<iced::Task<crate::app::Message>> {
        use crate::command::{CmdResult, PointField};
        use crate::command::result::DocumentEdit;
        let i = self.active_tab;
        // Every command's prompt comes through here: read the settings only
        // for a command at a point field.
        self.tabs[i].active_cmd.as_ref()?.point_field()?;
        let s = c3d::point_creation_settings(&self.tabs[i].scene.session.document)?;
        let mut answered = false;
        // A loop, not recursion: a divide of many points answers each.
        loop {
            let Some(field) = self.tabs[i].active_cmd.as_ref().and_then(|c| c.point_field()) else {
                return answered.then(|| self.apply_cmd_result(CmdResult::NeedPoint));
            };
            if matches!(self.point_ui.point_name, PointName::Asking) || (matches!(self.point_ui.point_name, PointName::Due) && s.prompt_names == 2) {
                self.point_ui.point_name = PointName::Asking;
                if !quiet || answered {
                    self.command_line.push_info(&crate::t!("Enter a point name:"));
                }
                return Some(iced::Task::none());
            }
            let answer = match field {
                PointField::Description if s.prompt_descriptions != 2 => {
                    if s.prompt_descriptions == 3 || s.default_description.is_empty() { ".".to_string() } else { s.default_description.clone() }
                }
                PointField::Elevation if s.prompt_elevations != 2 => {
                    if s.prompt_elevations == 3 { ".".to_string() } else { s.default_elevation.to_string() }
                }
                // The user's field: its prompt, as the command shows it.
                _ => return answered.then(|| self.apply_cmd_result(CmdResult::NeedPoint)),
            };
            answered = true;
            match self.tabs[i].active_cmd.as_mut()?.on_text_input(&answer).unwrap_or(CmdResult::NeedPoint) {
                CmdResult::NeedPoint | CmdResult::NeedPointQuiet => {}
                CmdResult::Edit(DocumentEdit::AddCogoPoint { position, description, elevation, echo, then }) => {
                    self.add_created_cogo_point(position, description, elevation, echo);
                    if let Some(line) = then {
                        self.command_line.push_output(&line);
                    }
                }
                r => return Some(self.apply_cmd_result(r)),
            }
        }
    }

    /// The name typed at "Enter a point name:" (Enter: none). Names are
    /// unique, case ignored, and kept in lower case (measured).
    pub(in crate::app) fn take_point_name(&mut self, typed: &str) -> iced::Task<crate::app::Message> {
        let name = typed.trim().to_lowercase();
        if !name.is_empty() {
            let doc = &self.tabs[self.active_tab].scene.session.document;
            if c3d::cogo_points(doc).iter().any(|p| p.name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(&name))) {
                self.command_line.push_output(&crate::t!("Unique name must be specified."));
                self.command_line.push_info(&crate::t!("Enter a point name:"));
                return iced::Task::none();
            }
        }
        self.point_ui.point_name = PointName::Given(Some(name).filter(|n| !n.is_empty()));
        self.apply_cmd_result(crate::command::CmdResult::NeedPoint)
    }

    /// The name the next written point takes: the one typed, or with
    /// Prompt For Point Names Automatic the point name template's next
    /// (lower case, measured: "point - (1)", "point - (2)").
    fn next_point_name(&mut self) -> Option<String> {
        let given = std::mem::take(&mut self.point_ui.point_name);
        if let PointName::Given(name) = given {
            return name;
        }
        let doc = &mut self.tabs[self.active_tab].scene.session.document;
        let s = c3d::point_creation_settings(doc)?;
        if s.prompt_names == 3 || s.point_name_template.is_empty() {
            return None;
        }
        let next = c3d::name_counter(doc, POINT_NAMES.0).unwrap_or(1).max(1);
        let name = s.point_name_template.replace(COUNTER, &next.to_string()).to_lowercase();
        let _ = c3d::set_name_counter(doc, POINT_NAMES, next + 1);
        Some(name)
    }

    /// A point of CREATEPOINTMANUAL: written at once on the layer the drawing's
    /// point creation settings name (else the current layer), then its
    /// northing and easting echoed. The command's points are one undo step.
    pub(super) fn add_created_cogo_point(&mut self, at: glam::DVec3, description: Option<String>, elevation: Option<f64>, echo: bool) {
        let i = self.active_tab;
        if self.tabs[i].history.pending.is_none() {
            let label = self.tabs[i].active_cmd.as_ref().map_or("CREATEPOINTMANUAL", |c| c.name());
            self.push_undo_snapshot(i, label);
        }
        let current = self.tabs[i].active_layer.clone();
        let doc = &mut self.tabs[i].scene.session.document;
        let layer = c3d::point_creation_layer(doc).filter(|l| doc.layers.get(l).is_some()).unwrap_or(current);
        let z = elevation.unwrap_or(c3d::NO_ELEVATION);
        match c3d::create_cogo_point(doc, Vector3::new(at.x, at.y, z), description.as_deref(), Some(&layer)) {
            Ok((point, _)) => {
                if let Some(name) = self.next_point_name() {
                    let doc = &mut self.tabs[i].scene.session.document;
                    if let Err(e) = c3d::set_cogo_point_name(doc, point, Some(&name)) {
                        self.command_line.push_error(&e.to_string());
                    }
                }
                let doc = &self.tabs[i].scene.session.document;
                // Coordinates as the drawing's units show them: its coordinate
                // precision (4 places where it keeps none), m or '.
                let unit = crate::modules::civil::point_alignment::unit_mark(doc.header.insertion_units);
                let places = c3d::ambient_precision(doc).coordinate.map_or(4, |p| p as usize);
                let (n, e) = (format!("{:.*}{unit}", places, at.y), format!("{:.*}{unit}", places, at.x));
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_entities(&[(point, ChangeKind::Added)]);
                if echo {
                    self.command_line.push_output(&crate::tf!("N: {}   E: {}", n, e));
                }
            }
            Err(document::error::DxfError::Parse(message)) => self.command_line.push_error(&message),
            Err(e) => self.command_line.push_error(&e.to_string()),
        }
    }

    /// The Name row of a selected network part (a structure or a pipe): the typed name.
    pub(super) fn commit_network_part_name(&mut self) -> iced::Task<crate::app::Message> {
        let i = self.active_tab;
        let field = crate::entities::civil::NETWORK_PART_NAME;
        self.tabs[i].properties.active_field = None;
        let Some(typed) = self.tabs[i].properties.edit_buf.remove(&crate::ui::properties::FieldKey::Geom(field)) else {
            return iced::Task::none();
        };
        let name = typed.trim().to_string();
        let handles = self.property_target_handles(i);
        self.push_undo_snapshot(i, "PROPERTIES");
        for h in handles {
            match c3d::set_network_part_name(&mut self.tabs[i].scene.session.document, h, &name) {
                Err(document::error::DxfError::Parse(message)) => self.command_line.push_error(&message),
                Err(e) => self.command_line.push_error(&e.to_string()),
                Ok(()) => {}
            }
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
        iced::Task::none()
    }

    /// The Slope row of the selected pipes: the typed fall in percent
    /// (`2`, `2%` or `-1.5 %`), each pipe's start held and its end's
    /// elevation moved.
    pub(super) fn commit_pipe_slope(&mut self) -> iced::Task<crate::app::Message> {
        let i = self.active_tab;
        let field = crate::entities::civil::PIPE_SLOPE;
        self.tabs[i].properties.active_field = None;
        let Some(typed) = self.tabs[i].properties.edit_buf.remove(&crate::ui::properties::FieldKey::Geom(field)) else {
            return iced::Task::none();
        };
        let Some(percent) = typed.trim().trim_end_matches('%').trim().parse::<f64>().ok().filter(|v| v.is_finite()) else {
            self.command_line.push_error(&crate::t!("Invalid input"));
            self.refresh_properties();
            return iced::Task::none();
        };
        let handles = self.property_target_handles(i);
        self.push_undo_snapshot(i, "PROPERTIES");
        for h in handles {
            match c3d::set_pipe_slope(&mut self.tabs[i].scene.session.document, h, c3d::PipeSlope::Fall(percent / 100.0)) {
                Err(document::error::DxfError::Parse(message)) => self.command_line.push_error(&message),
                Err(e) => self.command_line.push_error(&e.to_string()),
                Ok(()) => {}
            }
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
        iced::Task::none()
    }

    /// An insertion-point row of the selected structures (Easting, Northing
    /// or Elevation): the structure moves, its connected pipes' ends with it.
    pub(super) fn commit_structure_position(&mut self, field: &'static str) -> iced::Task<crate::app::Message> {
        use crate::entities::civil as cv;
        let i = self.active_tab;
        self.tabs[i].properties.active_field = None;
        let Some(typed) = self.tabs[i].properties.edit_buf.remove(&crate::ui::properties::FieldKey::Geom(field)) else {
            return iced::Task::none();
        };
        let Some(value) = typed.trim().parse::<f64>().ok().filter(|v| v.is_finite()) else {
            self.command_line.push_error(&crate::t!("Invalid input"));
            self.refresh_properties();
            return iced::Task::none();
        };
        let handles = self.property_target_handles(i);
        self.push_undo_snapshot(i, "PROPERTIES");
        for h in handles {
            let doc = &mut self.tabs[i].scene.session.document;
            let at = match doc.get_entity(h) {
                Some(EntityType::Extended(x)) => match &x.data {
                    document::entities::ExtendedEntityData::Civil(a) => a.structure_position(),
                    _ => None,
                },
                _ => None,
            };
            let Some(mut at) = at else { continue };
            match field {
                cv::STRUCTURE_EASTING => at.x = value,
                cv::STRUCTURE_NORTHING => at.y = value,
                _ => at.z = value,
            }
            match c3d::set_structure_values(doc, h, &c3d::StructureValuesUpdate { insertion: Some(at), rotation: None }) {
                Err(document::error::DxfError::Parse(message)) => self.command_line.push_error(&message),
                Err(e) => self.command_line.push_error(&e.to_string()),
                Ok(()) => {}
            }
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
        iced::Task::none()
    }

    /// The Part Size row of the selected pipes: each takes the chosen
    /// catalog size, its inverts kept.
    pub(in crate::app) fn write_pipe_part_size(&mut self, size: String) -> iced::Task<crate::app::Message> {
        let i = self.active_tab;
        let handles = self.property_target_handles(i);
        self.push_undo_snapshot(i, "PROPERTIES");
        for h in handles {
            match c3d::set_pipe_part_size(&mut self.tabs[i].scene.session.document, h, &size) {
                Err(document::error::DxfError::Parse(message)) => self.command_line.push_error(&message),
                Err(e) => self.command_line.push_error(&e.to_string()),
                Ok(()) => {}
            }
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
        iced::Task::none()
    }

    /// A size field row of the selected structures (`field` one of
    /// `STRUCTURE_SIZE_FIELDS`): each takes its family's size with that field
    /// at `value` (inches) and its other size fields as they are.
    pub(in crate::app) fn write_structure_part_size(&mut self, field: &'static str, value: String) -> iced::Task<crate::app::Message> {
        use crate::entities::civil as cv;
        let i = self.active_tab;
        let Some(&(code, _, _)) = cv::STRUCTURE_SIZE_FIELDS.iter().find(|f| f.1 == field) else {
            return iced::Task::none();
        };
        let Some(value) = value.trim().trim_end_matches('"').trim().parse::<f64>().ok().filter(|v| v.is_finite()) else {
            self.command_line.push_error(&crate::t!("Invalid input"));
            self.refresh_properties();
            return iced::Task::none();
        };
        let handles = self.property_target_handles(i);
        self.push_undo_snapshot(i, "PROPERTIES");
        for h in handles {
            let doc = &mut self.tabs[i].scene.session.document;
            let size = match doc.get_entity(h) {
                Some(EntityType::Extended(x)) => match &x.data {
                    document::entities::ExtendedEntityData::Civil(a) => cv::structure_part_size(a, doc),
                    _ => None,
                },
                _ => None,
            };
            let Some((family, mut values)) = size else { continue };
            match values.iter_mut().find(|v| v.0 == code) {
                Some(slot) => slot.1 = value,
                None => continue,
            }
            match c3d::set_structure_part_size(doc, h, &family, &values) {
                Err(document::error::DxfError::Parse(message)) => self.command_line.push_error(&message),
                Err(e) => self.command_line.push_error(&e.to_string()),
                Ok(()) => {}
            }
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
        iced::Task::none()
    }

    /// The Style row of the selected surfaces: each TIN, grid or volume
    /// surface gets the surface style of that name, or a copy of its own.
    pub(in crate::app) fn write_surface_style(&mut self, value: String) -> iced::Task<crate::app::Message> {
        if value == crate::entities::civil::new_surface_style_entry() {
            return self.copy_surface_styles();
        }
        let i = self.active_tab;
        let handles = self.property_target_handles(i);
        let choices = crate::entities::civil::surface_style_choices(&self.tabs[i].scene.session.document);
        let Some(style) = choices.iter().find(|s| s.0 == value).map(|s| s.1) else {
            return iced::Task::none();
        };
        self.push_undo_snapshot(i, "PROPERTIES");
        for h in handles {
            let doc = &mut self.tabs[i].scene.session.document;
            if c3d::surface_style(doc, h).is_none_or(|s| s == style) {
                continue;
            }
            if let Err(e) = c3d::set_surface_style(doc, h, style) {
                self.command_line.push_error(&e.to_string());
            }
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
        iced::Task::none()
    }

    /// The Style row of the selected alignments or profiles: each gets the
    /// style of that name. An alignment's label groups keep their styles.
    pub(in crate::app) fn write_civil_style(&mut self, field: &'static str, value: &str) -> iced::Task<crate::app::Message> {
        use crate::entities::civil as cv;
        type Read = fn(&document::CadDocument, Handle) -> Option<Handle>;
        type Write = fn(&mut document::CadDocument, Handle, Handle) -> Result<(), document::error::DxfError>;
        let (kind, held, set): (_, Read, Write) = if field == cv::ALIGNMENT_STYLE {
            (c3d::CivilStyleKind::Alignment, c3d::alignment_style, c3d::set_alignment_style)
        } else {
            (c3d::CivilStyleKind::Profile, c3d::profile_style, c3d::set_profile_style)
        };
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let Some(style) = cv::style_choices(doc, kind).into_iter().find(|s| s.0 == value).map(|s| s.1) else {
            return iced::Task::none();
        };
        let mut handles = self.property_target_handles(i);
        handles.retain(|h| held(&self.tabs[i].scene.session.document, *h).is_some_and(|s| s != style));
        if handles.is_empty() {
            return iced::Task::none();
        }
        self.push_undo_snapshot(i, "PROPERTIES");
        for h in handles {
            if let Err(e) = set(&mut self.tabs[i].scene.session.document, h, style) {
                self.command_line.push_error(&e.to_string());
            }
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
        iced::Task::none()
    }

    /// A parcel's Information row written to the selected parcels (Style,
    /// Parcel Area Label Style, Label Is Pinned, Name, Description). A
    /// cleared name gives the parcel back its style's name template.
    pub(in crate::app) fn write_parcel_property(&mut self, field: &'static str, value: String) -> iced::Task<crate::app::Message> {
        use crate::entities::civil as cv;
        let i = self.active_tab;
        let handles = self.property_target_handles(i);
        self.push_undo_snapshot(i, "PROPERTIES");
        let choices = c3d::parcel_style_choices(&self.tabs[i].scene.session.document, "AeccCreateParcelFromObjects");
        let pick = |list: &[(String, Handle)]| list.iter().find(|s| s.0 == value).map(|s| s.1);
        for h in handles {
            let doc = &mut self.tabs[i].scene.session.document;
            let Some(mut p) = c3d::parcel_properties(doc, h) else { continue };
            match field {
                cv::PARCEL_STYLE => match pick(&choices.parcel_styles) {
                    Some(s) => p.style = s,
                    None => continue,
                },
                cv::PARCEL_AREA_LABEL_STYLE => match pick(&choices.area_label_styles) {
                    Some(s) => p.area_label_style = s,
                    None => continue,
                },
                cv::PARCEL_PINNED => p.pinned = value == "True",
                cv::PARCEL_SHOW_TOOLTIPS => p.show_tooltips = value == "Yes" || value == crate::t!("Yes"),
                cv::PARCEL_NAME_FIELD => {
                    let typed = value.trim();
                    // The template's own name typed back keeps the template.
                    let templated = p.name.is_none() && c3d::parcel_name(doc, h).as_deref() == Some(typed);
                    p.name = (!typed.is_empty() && !templated).then(|| typed.to_string());
                }
                cv::PARCEL_DESCRIPTION => p.description = value.clone(),
                _ => continue,
            }
            match c3d::set_parcel_properties(doc, h, &p) {
                Err(document::error::DxfError::Parse(message)) => self.command_line.push_error(&message),
                Err(e) => self.command_line.push_error(&e.to_string()),
                Ok(()) => {}
            }
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
        iced::Task::none()
    }

    /// The Parcel Address or Parcel Tax ID row of the selected parcels: the
    /// typed value written with the other one kept.
    pub(super) fn commit_parcel_info(&mut self, field: &'static str) -> iced::Task<crate::app::Message> {
        let i = self.active_tab;
        self.tabs[i].properties.active_field = None;
        let Some(typed) = self.tabs[i].properties.edit_buf.remove(&crate::ui::properties::FieldKey::Geom(field)) else {
            return iced::Task::none();
        };
        let typed = typed.trim().to_string();
        let tax = if field == crate::entities::civil::PARCEL_TAX_ID {
            match typed.parse::<i32>() {
                Ok(v) => Some(v),
                Err(_) => {
                    self.command_line.push_error(&crate::t!("Enter a number."));
                    self.refresh_properties();
                    return iced::Task::none();
                }
            }
        } else {
            None
        };
        let handles = self.property_target_handles(i);
        self.push_undo_snapshot(i, "PROPERTIES");
        for h in handles {
            let doc = &mut self.tabs[i].scene.session.document;
            let Some(info) = c3d::parcel_info(doc, h) else { continue };
            let address = if tax.is_none() { typed.clone() } else { info.address.unwrap_or_default() };
            let tax_id = tax.or(info.tax_id).unwrap_or(0);
            match c3d::set_parcel_info(doc, h, &address, tax_id) {
                Err(document::error::DxfError::Parse(message)) => self.command_line.push_error(&message),
                Err(e) => self.command_line.push_error(&e.to_string()),
                Ok(()) => {}
            }
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
        iced::Task::none()
    }

    /// The Parcel Number row of the selected parcels (measured): a whole
    /// number, else "'Parcel Number' validation error.  Please enter an
    /// integer." (beyond 32 bits "... value 'N' out of range."); a number
    /// another parcel of the site has leaves the parcel as it was. A parcel
    /// without a name of its own takes its style's name for the number.
    pub(super) fn commit_parcel_number(&mut self) -> iced::Task<crate::app::Message> {
        let i = self.active_tab;
        let field = crate::entities::civil::PARCEL_NUMBER_FIELD;
        self.tabs[i].properties.active_field = None;
        let Some(typed) = self.tabs[i].properties.edit_buf.remove(&crate::ui::properties::FieldKey::Geom(field)) else {
            return iced::Task::none();
        };
        let typed = typed.trim().to_string();
        let number = match typed.parse::<i64>() {
            Ok(v) => match i32::try_from(v) {
                Ok(v) => v,
                Err(_) => {
                    self.command_line.push_error(&crate::tf!("'Parcel Number' validation error - value '{}' out of range.", typed));
                    self.refresh_properties();
                    return iced::Task::none();
                }
            },
            Err(_) => {
                self.command_line.push_error(&crate::t!("'Parcel Number' validation error.  Please enter an integer."));
                self.refresh_properties();
                return iced::Task::none();
            }
        };
        let handles = self.property_target_handles(i);
        self.push_undo_snapshot(i, "PROPERTIES");
        for h in handles {
            let doc = &mut self.tabs[i].scene.session.document;
            let parcel_of = |e: &document::EntityType| match e {
                document::EntityType::Extended(x) => match &x.data {
                    document::entities::ExtendedEntityData::Civil(a) if a.dxf_name == "AECC_PARCEL" => a.parcel_site().zip(a.parcel_face().map(|f| f.0)),
                    _ => None,
                },
                _ => None,
            };
            let Some((site, own)) = doc.get_entity(h).and_then(parcel_of) else { continue };
            if own == number {
                continue;
            }
            let taken = doc.entities().any(|e| e.common().handle != h && parcel_of(e) == Some((site, number)));
            if taken {
                continue;
            }
            // A number typed in the palette leaves the site's counters as
            // they are (measured: 1 to 30 and 5 to 2 kept next manual 1 and
            // next automatic 2, even with 2 taken).
            let counters = c3d::site_settings(doc, Handle::new(site));
            let result = c3d::renumber_parcels(doc, Handle::new(site), &[h], number, 1).and_then(|_| counters.map_or(Ok(()), |c| c3d::set_site_settings(doc, Handle::new(site), &c)));
            if let Err(e) = result {
                self.command_line.push_error(&e.to_string());
            }
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
        iced::Task::none()
    }

    /// The Name row of a selected COGO point: the typed name, none when cleared.
    pub(super) fn commit_cogo_point_name(&mut self) -> iced::Task<crate::app::Message> {
        let i = self.active_tab;
        let field = crate::entities::civil::COGO_POINT_NAME;
        self.tabs[i].properties.active_field = None;
        let Some(typed) = self.tabs[i].properties.edit_buf.remove(&crate::ui::properties::FieldKey::Geom(field)) else {
            return iced::Task::none();
        };
        let name = Some(typed.trim()).filter(|t| !t.is_empty());
        let handles = self.property_target_handles(i);
        self.push_undo_snapshot(i, "PROPERTIES");
        for h in handles {
            match c3d::set_cogo_point_name(&mut self.tabs[i].scene.session.document, h, name) {
                Err(document::error::DxfError::Parse(message)) => self.command_line.push_error(&message),
                Err(e) => self.command_line.push_error(&e.to_string()),
                Ok(()) => {}
            }
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
        iced::Task::none()
    }
}
