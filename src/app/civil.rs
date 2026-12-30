//! The civil commands carried out: each [`SurfaceRequest`] of a civil command written into the
//! drawing as native Civil 3D records by the codec's civil writers, as one undo step.

use document::classes::aec::civil as c3d;
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};

use crate::app::OpenCADStudio;
use crate::modules::civil::quick_profile::surface_along;
use crate::modules::surface::command::{civil_class, SurfaceRequest};
use crate::scene::ChangeKind;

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
    let container = arch(document, line)?.feature_line_container()?;
    let document::objects::ObjectType::Civil(o) = document.objects.get(&Handle::new(container))? else { return None };
    // A siteless line's own container lists no members.
    let members = o.site_members();
    let index = members.iter().position(|h| *h == line.value()).or_else(|| members.is_empty().then_some(0))?;
    let topology = o.topology()?;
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
        if !(l > 0.0) || g1 == g2 {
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
        let layer = self.tabs[i].active_layer.clone();
        let layer = Some(layer.as_str());
        let refused = |e: document::error::DxfError| match e {
            document::error::DxfError::Parse(message) => message,
            e => e.to_string(),
        };
        if name == "REBUILDCORRIDOR" {
            // Nothing is written: no undo step, and the drawing stays unmodified.
            return self.rebuild_corridors(i, &req.objects[0]);
        }
        let mut changes: Vec<(Handle, ChangeKind)> = Vec::new();
        let message = match name {
            "CREATEPOINTS" => {
                if req.points.is_empty() {
                    return Ok(String::new());
                }
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                // One pass over the point database for all of them.
                let new: Vec<_> = req.points.iter().map(|p| (None, Vector3::new(p.x, p.y, p.z), None)).collect();
                // Nothing written on a refusal: the drawing is as it was.
                let handles = c3d::create::add_cogo_points(doc, &new, layer).map_err(refused)?;
                changes.extend(handles.into_iter().map(|h| (h, ChangeKind::Added)));
                crate::tf!("{} point(s) created.", changes.len()).into_owned()
            }
            "CREATEPOINTLABELSTYLE" => {
                let points = req.objects[0].clone();
                let height = req.values.get("height").copied();
                let color = req.values.get("color").copied();
                if height.is_some_and(|h| !(h > 0.0)) || color.is_some_and(|c| !(1.0..=255.0).contains(&c) || c.fract() != 0.0) {
                    return Err(crate::t!("The text height must be positive and the color 1 to 255.").into_owned());
                }
                let orientation = req.text("orientation").and_then(|t| crate::modules::civil::LABEL_ORIENTATIONS.iter().position(|o| *o == t)).map(|o| o as i32);
                // The height is given as plotted, as the style editor shows
                // it: millimetres, or inches in an imperial drawing; the
                // style keeps it in drawing units.
                let units = self.tabs[i].scene.session.document.header.insertion_units;
                let typed_mm = if matches!(units, 1 | 2 | 3 | 10 | 21) { 25.4 } else { 1.0 };
                let height = match crate::entities::units::insunits_to_mm(units) {
                    Some(unit_mm) if units != 0 => height.map(|h| h * typed_mm / unit_mm),
                    _ => height,
                };
                let named = req.text("name").map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                // The name given, else the first free "Point Label Style n".
                let mut k = 1;
                let (style, h) = loop {
                    let style = named.clone().unwrap_or_else(|| format!("Point Label Style {k}"));
                    let made = c3d::add_point_label_style(doc, &style, |s| {
                        if orientation.is_some() {
                            s.settings.orientation = orientation;
                        }
                        for c in &mut s.components {
                            if height.is_some() {
                                c.height = height;
                            }
                            if let Some(c3) = color {
                                c.text_color = Some(document::types::Color::from_index(c3 as i16));
                            }
                        }
                    });
                    match made {
                        Ok(h) => break (style, h),
                        Err(e) if named.is_some() && e.to_string().contains("exists") => {
                            return Err(crate::tf!("A label style named {} already exists.", style).into_owned());
                        }
                        Err(e) if k < 1000 && e.to_string().contains("exists") => k += 1,
                        Err(e) => return Err(refused(e)),
                    }
                };
                for p in &points {
                    c3d::set_cogo_point_label_style(doc, *p, h).map_err(refused)?;
                    changes.push((*p, ChangeKind::Modified));
                }
                crate::tf!("Label style {} created and given to {} point(s).", style, points.len()).into_owned()
            }
            "CREATEALIGNMENT" => {
                let doc = &self.tabs[i].scene.session.document;
                let entity = req.objects[0].first().and_then(|h| doc.get_entity(*h)).ok_or("no object")?;
                let points = vertices(entity)?;
                // The walk's first segment always becomes a line: a bulged
                // first segment has no spanning slot ahead of it.
                if points[0].1 != 0.0 {
                    return Err(crate::t!("An alignment cannot start with an arc; make the polyline start on a straight segment.").into_owned());
                }
                let radius = req.value("radius", 0.0);
                let spiral = req.value("spiral", 0.0);
                let corner = if radius <= 0.0 {
                    c3d::VertexCurve::None
                } else if spiral <= 0.0 {
                    c3d::VertexCurve::Arc(radius)
                } else {
                    c3d::VertexCurve::SpiralCurveSpiral { spiral_in: spiral, radius, spiral_out: spiral }
                };
                let kind = match req.text("type") {
                    Some("Utility") => c3d::AlignmentKind::Utility,
                    Some("Rail") => c3d::AlignmentKind::Rail { gauge: req.value("gauge", 1.435) },
                    _ => c3d::AlignmentKind::Centerline,
                };
                let alignment = next_name(doc, "AECC_ALIGNMENT", "Alignment");
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                // Per inner vertex a curve: a bulged segment becomes the fixed
                // arc through its bulge's start, middle and end (it spans that
                // vertex to the next one, which gets no line); the radius and
                // spiral treatment is tangent to the lines beside the vertex,
                // so it only fits where both are written — beside a bulged
                // segment the polyline's own corner stands.
                let curves: Vec<c3d::VertexCurve> = (0..points.len().saturating_sub(2))
                    .map(|j| {
                        if points[j + 1].1 != 0.0 {
                            let (a, b) = (points[j + 1].0, points[j + 2].0);
                            return ocs_geom::geom2d::BulgeArc::from_bulge([a.x, a.y], [b.x, b.y], points[j + 1].1)
                                .map(|arc| {
                                    let mid = arc.sample(0.5);
                                    c3d::VertexCurve::FixedArc { mid: Vector2::new(mid[0], mid[1]) }
                                })
                                .unwrap_or(c3d::VertexCurve::None);
                        }
                        if points[j].1 != 0.0 {
                            c3d::VertexCurve::None
                        } else {
                            corner
                        }
                    })
                    .collect();
                let vertices: Vec<Vector2> = points.iter().map(|p| Vector2::new(p.0.x, p.0.y)).collect();
                let h = c3d::add_alignment_of_kind(doc, &alignment, &vertices, &curves, kind, layer).map_err(refused)?;
                changes.push((h, ChangeKind::Added));
                crate::tf!("Alignment {} created.", alignment).into_owned()
            }
            "CREATEOFFSETALIGNMENT" => {
                let parent = *req.objects[0].first().ok_or("no alignment")?;
                let offset = req.value("offset", 3.5);
                let alignment = next_name(&self.tabs[i].scene.session.document, "AECC_ALIGNMENT", "Alignment");
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let h = c3d::add_offset_alignment(doc, parent, &alignment, offset, None, layer).map_err(refused)?;
                changes.push((parent, ChangeKind::Modified));
                changes.push((h, ChangeKind::Added));
                crate::tf!("Offset alignment {} created.", alignment).into_owned()
            }
            "ADDDESIGNSPEEDS" | "ADDSTATIONEQUATIONS" => {
                let alignment = *req.objects[0].first().ok_or("no alignment")?;
                if req.points.is_empty() {
                    return Err(crate::t!("No stations given.").into_owned());
                }
                let label = arch(&self.tabs[i].scene.session.document, alignment).and_then(|a| a.decode().strings.get(3).cloned()).unwrap_or_default();
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                changes.push((alignment, ChangeKind::Modified));
                if name == "ADDDESIGNSPEEDS" {
                    let mut speeds: Vec<(f64, f64)> = req.points.iter().map(|p| (p.x, p.y)).collect();
                    speeds.sort_by(|a, b| a.0.total_cmp(&b.0));
                    c3d::add_design_speeds(doc, alignment, &speeds).map_err(refused)?;
                    crate::tf!("{} design speed(s) added to {}.", speeds.len(), label).into_owned()
                } else {
                    let increasing = req.text("direction") != Some(crate::modules::civil::EQUATION_DIRECTIONS[1]);
                    let mut equations: Vec<(f64, f64, bool)> = req.points.iter().map(|p| (p.x, p.y, increasing)).collect();
                    equations.sort_by(|a, b| a.0.total_cmp(&b.0));
                    c3d::add_station_equations(doc, alignment, &equations).map_err(refused)?;
                    crate::tf!("{} station equation(s) added to {}.", equations.len(), label).into_owned()
                }
            }
            "ADDSUPERELEVATION" => {
                let alignment = *req.objects[0].first().ok_or("no alignment")?;
                let (nc, e, lr) = (req.value("normal", 0.02), req.value("rate", 0.06), req.value("runoff", 30.0));
                if !(nc > 0.0 && e > nc && lr > 0.0) {
                    return Err(crate::t!("The superelevation needs a rate above the normal slope and a positive runoff length.").into_owned());
                }
                let a = arch(&self.tabs[i].scene.session.document, alignment).ok_or("no alignment")?;
                let elements = alignment_curves(a).ok_or_else(|| crate::t!("The alignment cannot be solved.").into_owned())?;
                if elements.is_empty() {
                    return Err(crate::t!("The alignment has no curves.").into_owned());
                }
                // Each curve: from level crown through reverse crown to full superelevation a
                // third of the runoff into the curve, and back the same way at its end. Lane
                // slopes run away from the crown; the outside of the curve rises.
                let curves: Vec<c3d::SuperelevationCurve> = elements
                    .iter()
                    .map(|&(element, s0, s1, left)| {
                        let mid = (s0 + s1) / 2.0;
                        let (begin, end) = ((s0 + lr / 3.0).min(mid), (s1 - lr / 3.0).max(mid));
                        let side = |outside: f64, inside: f64| {
                            let (l, r) = if left { (inside, outside) } else { (outside, inside) };
                            [l, l, r, r, l, l, r, r]
                        };
                        let station = |kind, station, ending, slopes| c3d::CriticalStation { kind, station, ending, slopes };
                        use c3d::CriticalStationKind as K;
                        c3d::SuperelevationCurve {
                            element,
                            stations: vec![
                                station(K::LevelCrown, begin - lr, false, side(0.0, -nc)),
                                station(K::ReverseCrown, begin - lr + lr * nc / e, false, side(nc, -nc)),
                                station(K::BeginFullSuper, begin, false, side(e, -e)),
                                station(K::EndFullSuper, end, true, side(e, -e)),
                                station(K::ReverseCrown, end + lr - lr * nc / e, true, side(nc, -nc)),
                                station(K::LevelCrown, end + lr, true, side(0.0, -nc)),
                            ],
                        }
                    })
                    .collect();
                self.push_undo_snapshot(i, name);
                c3d::add_superelevation(&mut self.tabs[i].scene.session.document, alignment, &curves).map_err(refused)?;
                changes.push((alignment, ChangeKind::Modified));
                crate::tf!("Superelevation added to {} curve(s).", curves.len()).into_owned()
            }
            "-CREATESURFACE" => {
                let doc = &self.tabs[i].scene.session.document;
                let cogo = c3d::cogo_points(doc);
                // The first COGO point of each number, as a search from the start finds it.
                let mut by_number = std::collections::HashMap::new();
                for c in &cogo {
                    by_number.entry(c.number).or_insert(c.position);
                }
                let mut points: Vec<Vector3> = Vec::new();
                let mut taken = std::collections::HashSet::new();
                for h in &req.objects[0] {
                    let p = match doc.get_entity(*h) {
                        Some(EntityType::Point(p)) => Some(p.location),
                        Some(EntityType::Extended(x)) => match &x.data {
                            document::entities::ExtendedEntityData::Civil(a) => a
                                .cogo_point_number()
                                .and_then(|n| by_number.get(&n).copied()),
                            _ => None,
                        },
                        _ => None,
                    };
                    // A surface takes one point per plan position.
                    // As `==` has it: -0.0 is 0.0 (+ 0.0 makes it so), and NaN matches nothing.
                    if let Some(p) = p.filter(|p| p.x.is_nan() || p.y.is_nan() || taken.insert(((p.x + 0.0).to_bits(), (p.y + 0.0).to_bits()))) {
                        points.push(p);
                    }
                }
                // Standard breaklines add their own vertices, so strings alone make a surface.
                if points.len() < 3 && req.objects[1].is_empty() {
                    return Err(crate::t!("A surface needs three or more points apart in plan.").into_owned());
                }
                let count = points.len();
                // The points, then the selected breaklines and outer boundary, each a definition
                // whose lines come from the selected objects.
                let definition = |operation, texts: &[&str], sources: &[Handle]| c3d::TinDefinition {
                    operation,
                    id: [0; 16],
                    texts: texts.iter().map(|t| t.to_string()).collect(),
                    sources: sources.iter().map(|h| h.value()).collect(),
                };
                // A feature line's arcs become chords within 1 mm.
                let mid_ordinate = 0.001 * 1000.0 / super::commands::units_mm(doc.header.insertion_units);
                let lines = |sources: &[Handle]| c3d::TinLines {
                    objects: sources.len() as u32,
                    polylines: Vec::new(),
                    mid_ordinate,
                    maximum_distance: 0.0,
                    weeding_distance: 0.0,
                    weeding_angle: 0.0,
                };
                let mut definitions = Vec::new();
                if !points.is_empty() {
                    definitions.push(definition(c3d::TinOperation::AddPoints(points), &[], &[]));
                }
                if let breaklines @ [_, ..] = req.objects[1].as_slice() {
                    let operation = c3d::TinOperation::Breaklines(c3d::TinBreaklineType::Standard, lines(breaklines));
                    definitions.push(definition(operation, &["Breaklines"], breaklines));
                }
                if let boundary @ [_, ..] = req.objects[2].as_slice() {
                    let operation = c3d::TinOperation::Boundary { boundary_type: c3d::TinBoundaryType::Outer, non_destructive: false, lines: lines(boundary) };
                    definitions.push(definition(operation, &["Boundary"], boundary));
                }
                let surface = next_name(doc, "AECC_TIN_SURFACE", "Surface");
                self.push_undo_snapshot(i, name);
                let h = c3d::add_tin_surface_with(&mut self.tabs[i].scene.session.document, &surface, &definitions, false, layer).map_err(refused)?;
                changes.push((h, ChangeKind::Added));
                match req.objects[1].len() {
                    0 => crate::tf!("Surface {} created from {} point(s).", surface, count).into_owned(),
                    lines => crate::tf!("Surface {} created from {} point(s) and {} breakline(s).", surface, count, lines).into_owned(),
                }
            }
            "ADDSURFACEBREAKLINES" | "ADDSURFACEBOUNDARIES" => {
                let doc = &self.tabs[i].scene.session.document;
                let surface = match req.objects[0].first() {
                    Some(surface) => *surface,
                    None => newest_empty_surface(doc).ok_or_else(|| crate::t!("Select a TIN surface.").into_owned())?,
                };
                let sources = req.objects[1].as_slice();
                if sources.is_empty() {
                    return Err(crate::t!("Select lines or polylines for the surface.").into_owned());
                }
                // A feature line's arcs become chords within 1 mm.
                let mid_ordinate = 0.001 * 1000.0 / super::commands::units_mm(doc.header.insertion_units);
                let lines = c3d::TinLines { objects: sources.len() as u32, polylines: Vec::new(), mid_ordinate, maximum_distance: 0.0, weeding_distance: 0.0, weeding_angle: 0.0 };
                let kind = req.text("type");
                let (operation, text) = if name == "ADDSURFACEBREAKLINES" {
                    let kind = match kind {
                        Some("Proximity") => c3d::TinBreaklineType::Proximity,
                        Some("Non-destructive") => c3d::TinBreaklineType::NonDestructive,
                        _ => c3d::TinBreaklineType::Standard,
                    };
                    (c3d::TinOperation::Breaklines(kind, lines), "Breaklines")
                } else {
                    let boundary_type = match kind {
                        Some("Show") => c3d::TinBoundaryType::Show,
                        Some("Hide") => c3d::TinBoundaryType::Hide,
                        Some("Data clip") => c3d::TinBoundaryType::DataClip,
                        _ => c3d::TinBoundaryType::Outer,
                    };
                    (c3d::TinOperation::Boundary { boundary_type, non_destructive: req.text("cut") == Some("Yes"), lines }, "Boundary")
                };
                let empty = arch(doc, surface).is_some_and(is_empty_surface);
                let definitions = arch(doc, surface).and_then(|a| a.tin_definitions()).map(|(d, _)| d).unwrap_or_default();
                if !rebuilds_whole(&definitions) {
                    return Err(crate::t!("The surface is built from data outside the drawing (a file or an import), so it cannot be rebuilt here.").into_owned());
                }
                // The definition's name in the surface's list.
                let text = &format!("{text}{}", definitions.len() + 1);
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let written = match operation {
                    // An empty surface keeps no definitions to add to.
                    operation if empty => {
                        let sources = sources.iter().map(|h| h.value()).collect();
                        let definition = c3d::TinDefinition { operation, id: [0; 16], texts: vec![text.clone()], sources };
                        c3d::set_tin_surface_definitions(doc, surface, &[definition], false)
                    }
                    c3d::TinOperation::Breaklines(kind, _) => c3d::add_tin_surface_breakline(doc, surface, kind, sources, mid_ordinate, 0.0, 0.0, 0.0, text),
                    c3d::TinOperation::Boundary { boundary_type, non_destructive, .. } => c3d::add_tin_surface_boundary(doc, surface, boundary_type, non_destructive, sources, mid_ordinate, text),
                    _ => Ok(()),
                };
                if let Err(e) = written {
                    // A refused edit changes nothing.
                    self.discard_last_undo_entry(i);
                    return Err(refused(e));
                }
                crate::entities::civil::refresh_elevation_ranges(doc, surface);
                changes.push((surface, ChangeKind::Modified));
                let shown = arch(doc, surface).and_then(|a| a.surface_name()).unwrap_or_default();
                if name == "ADDSURFACEBREAKLINES" {
                    crate::tf!("{} breakline(s) added to surface {}.", sources.len(), shown).into_owned()
                } else {
                    crate::tf!("Boundary added to surface {}.", shown).into_owned()
                }
            }
            "CREATEPROFILE" => {
                let alignment = *req.objects[0].first().ok_or("no alignment")?;
                let pvis: Vec<Vector2> = req.points.iter().map(|p| Vector2::new(p.x, p.y)).collect();
                if pvis.len() < 2 {
                    return Err(crate::t!("A profile needs two or more PVIs.").into_owned());
                }
                let value = req.value("curve", 0.0);
                let curve = match req.text("curve_type") {
                    _ if value == 0.0 => c3d::VerticalCurve::None,
                    Some("K value") => c3d::VerticalCurve::ParabolaK(value),
                    Some("Radius") => c3d::VerticalCurve::ParabolaRadius(value),
                    _ => c3d::VerticalCurve::Parabola(value),
                };
                let curves = vec![curve; pvis.len() - 2];
                // Fixed entities: each curve's length from its grade change.
                let fixed = match req.text("layout") == Some(crate::modules::civil::PROFILE_LAYOUTS[1]) {
                    false => None,
                    true => Some(fixed_profile(&pvis, |change| match curve {
                        c3d::VerticalCurve::ParabolaK(k) => k * change * 100.0,
                        c3d::VerticalCurve::ParabolaRadius(r) => r * change,
                        c3d::VerticalCurve::Parabola(l) => l,
                        _ => 0.0,
                    })?),
                };
                let profile = next_name(&self.tabs[i].scene.session.document, "AECC_PROFILE", "Profile");
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let h = match &fixed {
                    Some(entities) => c3d::add_profile_entities(doc, alignment, &profile, entities, layer),
                    None => c3d::add_profile_with_curves(doc, alignment, &profile, &pvis, &curves, layer),
                }
                .map_err(refused)?;
                changes.push((alignment, ChangeKind::Modified));
                changes.push((h, ChangeKind::Added));
                crate::tf!("Profile {} created.", profile).into_owned()
            }
            "SURFACEINTERSECT" => {
                let pick = |slot: usize| req.objects[slot].first().copied().ok_or_else(|| crate::t!("Select a TIN surface.").into_owned());
                let (a, b) = (pick(0)?, pick(1)?);
                let min_length = req.value("min_length", 0.001);
                if min_length.is_nan() || min_length < 0.0 {
                    return Err(crate::t!("The minimum length cannot be negative.").into_owned());
                }
                let layer = self.tabs[i].active_layer.clone();
                // Worked out before the undo snapshot, so a refused pick leaves no empty undo step.
                let result = crate::scene::surface_intersect::compute(&self.tabs[i].scene.session.document, a, b, min_length)?;
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let (h, report) = crate::scene::surface_intersect::add(doc, a, b, &layer, min_length, &result)?;
                changes.push((h, ChangeKind::Added));
                let mut message = crate::tf!("Surface intersection: {} string(s), {} closed, {} long.", report.strings, report.closed, crate::entities::common::format_length(report.length)).into_owned();
                if report.coincident_edges > 0 {
                    message.push(' ');
                    message.push_str(&crate::tf!("The surfaces coincide over {}, outlined by {} grey string(s).", crate::entities::common::format_area(report.coincident_area), report.coincident_edges));
                }
                message
            }
            "SURFACETIE" => {
                use crate::scene::surface_tie::{self as tie, Corners, Missing, TieLink, TieSettings, TieSide};
                let base = req.objects[0].first().copied().ok_or_else(|| crate::t!("Select a base string.").into_owned())?;
                let target = req.objects[1].first().copied().ok_or_else(|| crate::t!("Select a TIN surface.").into_owned())?;
                let slope = |key: &str, default: &str| tie::parse_slope(req.text(key).unwrap_or(default)).ok_or_else(|| crate::t!("A slope is 1 in x, x:1 or a percentage.").into_owned());
                let (cut_grade, fill_grade) = (slope("cut", "1 in 2")?, slope("fill", "1 in 4")?);
                let (interval, max_distance) = (req.value("interval", 1.0), req.value("max_distance", 50.0));
                if !(interval > 0.0 && interval.is_finite() && max_distance > 0.0 && max_distance.is_finite()) {
                    return Err(crate::t!("The interval and the longest batter must be more than 0.").into_owned());
                }
                let chainage = |key: &str| match req.text(key).map(str::trim) {
                    None | Some(".") => Ok(None),
                    Some(text) => crate::entities::common::parse_typed_length(text).filter(|v| v.is_finite()).map(Some).ok_or_else(|| crate::t!("A chainage is a number, or . for the end of the string.").into_owned()),
                };
                let (start, stop) = (chainage("start")?, chainage("stop")?);
                if matches!((start, stop), (Some(a), Some(b)) if b < a) {
                    return Err(crate::t!("The end chainage is before the start chainage.").into_owned());
                }
                let side = match req.text("side") {
                    Some("Left") => TieSide::Left,
                    Some("Both") => TieSide::Both,
                    _ => TieSide::Right,
                };
                let corners = if req.text("corners") == Some("Square") { Corners::Square } else { Corners::Round };
                let yes = |key: &str| req.text(key) == Some("Yes");
                let settings = TieSettings { side, cut_grade, fill_grade, interval, corners, start, stop, max_distance, batter_lines: yes("lines") };
                let link = TieLink { base, target, alignment: req.objects[2].first().copied(), surface: None, settings };
                let layer = self.tabs[i].active_layer.clone();
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let (h, report) = tie::create(doc, link, &layer, yes("surface"))?;
                changes.push((h, ChangeKind::Added));
                let mut message = crate::tf!("Surface tie: {} batter(s), {} daylight string(s).", report.stations, report.strings).into_owned();
                if !report.missing.is_empty() {
                    let why = |m: Missing| match m {
                        Missing::OffSurface => crate::t!("off the surface"),
                        Missing::NotReached => crate::t!("not reached"),
                        Missing::InGap => crate::t!("in a gap"),
                    };
                    let mut listed: Vec<String> = report.missing.iter().take(20).map(|m| format!("{} ({})", crate::entities::common::format_length(m.chainage), why(m.why))).collect();
                    if report.missing.len() > 20 {
                        listed.push("...".into());
                    }
                    message.push(' ');
                    message.push_str(&crate::tf!("No daylight at {} station(s): {}.", report.missing.len(), listed.join(", ")));
                }
                if report.trimmed > 0 {
                    message.push(' ');
                    message.push_str(&crate::tf!("{} batter(s) cut off at inside corners.", report.trimmed));
                }
                if let Some(surface) = report.surface {
                    changes.push((surface, ChangeKind::Added));
                    message.push(' ');
                    message.push_str(&crate::t!("The batters' TIN surface is made too."));
                }
                message
            }
            "CREATESURFACEPROFILE" => {
                let alignment = *req.objects[0].first().ok_or("no alignment")?;
                let surface = *req.objects[1].first().ok_or_else(|| crate::t!("Select a TIN surface.").into_owned())?;
                let offset = req.value("offset", 0.0);
                let profile = next_name(&self.tabs[i].scene.session.document, "AECC_PROFILE", "Profile");
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                // A profile view needs elevations in the record to be made: the
                // longest stretch without a hole goes in, as it was sampled.
                // The profile is drawn from the surface itself.
                let runs: Vec<Vec<Vector2>> = if offset == 0.0 {
                    surface_along(doc, alignment, surface).into_iter().map(|run| run.chain).collect()
                } else {
                    crate::entities::civil::ground_runs(doc, alignment.value(), surface.value(), offset).unwrap_or_default()
                };
                let length = |run: &Vec<Vector2>| run[run.len() - 1].x - run[0].x;
                let chain = runs.iter().filter(|run| run.len() >= 2 && run.len() <= LONGEST_CHAIN).max_by(|a, b| length(a).total_cmp(&length(b)));
                let h = c3d::add_surface_profile_with_chain(doc, alignment, surface, &profile, offset, None, chain.map_or(&[], Vec::as_slice), layer).map_err(refused)?;
                crate::entities::civil::follow_surface(doc, h);
                changes.push((alignment, ChangeKind::Modified));
                changes.push((h, ChangeKind::Added));
                crate::tf!("Surface profile {} created.", profile).into_owned()
            }
            "CREATEOFFSETPROFILE" => {
                let doc = &self.tabs[i].scene.session.document;
                let alignment = *req.objects[0].first().ok_or("no alignment")?;
                let parent = arch(doc, alignment)
                    .and_then(|a| a.alignment_offset_parent())
                    .map(Handle::new)
                    .ok_or_else(|| crate::t!("Select an offset alignment.").into_owned())?;
                // The parent's newest profile, as a corridor takes its baseline's.
                let source = newest_profile(doc, parent).ok_or_else(|| crate::t!("The offset alignment's parent has no profile.").into_owned())?;
                let profile = next_name(doc, "AECC_PROFILE", "Profile");
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let h = c3d::add_offset_profile(doc, source, alignment, &profile, req.value("slope", 0.0), layer).map_err(refused)?;
                changes.extend([(parent, ChangeKind::Modified), (alignment, ChangeKind::Modified), (source, ChangeKind::Modified), (h, ChangeKind::Added)]);
                crate::tf!("Offset profile {} created.", profile).into_owned()
            }
            "CREATEPROFILEVIEW" => {
                let alignment = *req.objects[0].first().ok_or("no alignment")?;
                let corner = req.points.first().ok_or("no corner")?;
                let view = next_name(&self.tabs[i].scene.session.document, "AECC_PROFILE_VIEW", "Profile View");
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                // Surfaces (Quick Profile's Keep): a profile of each first.
                keep_surface_profiles(doc, alignment, &req.objects[1], layer).map_err(refused)?;
                // A range given at the closing prompt, both of its ends; none: the automatic one.
                let range = |lo: &str, hi: &str| -> Result<Option<(f64, f64)>, String> {
                    match (req.values.get(lo), req.values.get(hi)) {
                        (None, None) => Ok(None),
                        (Some(a), Some(b)) => Ok(Some((*a, *b))),
                        _ => Err(crate::t!("Give both ends of a station or elevation range.").into_owned()),
                    }
                };
                let mut stations = range("station_start", "station_end")?;
                let elevations = range("elevation_min", "elevation_max")?;
                // Another vertical exaggeration: the drawing's view style with it, or a new one.
                let style = match req.values.get("exaggeration").copied() {
                    None => None,
                    Some(v) => {
                        let found = doc.objects.values().find_map(|o| match o {
                            document::objects::ObjectType::Civil(a) if a.profile_view_style_settings().is_some_and(|s| s.vertical_exaggeration == v) => Some(a.handle),
                            _ => None,
                        });
                        match found {
                            Some(h) => Some(h),
                            None => Some(c3d::add_profile_view_style(doc, &format!("Exaggeration {v}"), v).map_err(refused)?),
                        }
                    }
                };
                let kinds: &[c3d::BandKind] = match req.text("bands") {
                    Some("Profile data") => &[c3d::BandKind::ProfileData],
                    Some("Vertical geometry") => &[c3d::BandKind::VerticalGeometry],
                    Some("Horizontal geometry") => &[c3d::BandKind::HorizontalGeometry],
                    Some("All") => &[c3d::BandKind::ProfileData, c3d::BandKind::VerticalGeometry, c3d::BandKind::HorizontalGeometry],
                    _ => &[],
                };
                let origin = Vector2::new(corner.x, corner.y);
                // A kept section shows the length it was taken along.
                if !req.objects[1].is_empty() && kinds.is_empty() && stations.is_none() {
                    stations = doc
                        .get_entity(alignment)
                        .and_then(crate::modules::civil::point_alignment::StationReader::of)
                        .map(|a| (a.start(), a.start() + a.length()));
                }
                if kinds.is_empty() {
                    let elevations = elevations.or_else(|| ground_elevations(doc, alignment, stations));
                    c3d::add_profile_view_with_style(doc, alignment, &view, origin, style, stations, elevations, layer).map_err(refused)?;
                } else if stations.is_some() || elevations.is_some() {
                    return Err(crate::t!("A view with bands takes the automatic range.").into_owned());
                } else {
                    let bands: Vec<c3d::ProfileViewBand> = kinds.iter().map(|k| c3d::ProfileViewBand::new(*k)).collect();
                    c3d::add_profile_view_with_bands(doc, alignment, &view, origin, style, &bands, layer).map_err(refused)?;
                }
                // The view brings its label groups: redraw everything.
                crate::tf!("Profile view {} created.", view).into_owned()
            }
            "CREATEFEATURELINE" => {
                let doc = &self.tabs[i].scene.session.document;
                let paths = req.objects[0]
                    .iter()
                    .filter_map(|h| doc.get_entity(*h))
                    .map(|e| {
                        let points = vertices(e)?;
                        Ok(points
                            .into_iter()
                            .map(|(point, bulge)| c3d::FeatureLineVertex { point, bulge, elevation_point: false })
                            .collect::<Vec<_>>())
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                let mut site = last_site(doc);
                let first = next_name(doc, "AECC_FEATURE_LINE", "Feature Line");
                let site_name = next_name(doc, "AECC_PARCEL", "Site");
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let base = first.rsplit_once(' ').and_then(|(_, n)| n.parse::<usize>().ok()).unwrap_or(1);
                for (k, points) in paths.iter().enumerate() {
                    let line = format!("Feature Line {}", base + k);
                    let h = add_on_site(doc, &mut site, &site_name, |doc, s| {
                        c3d::add_feature_line_vertices(doc, s, &line, points, layer)
                    })
                    .map_err(refused)?;
                    changes.push((h, ChangeKind::Added));
                }
                crate::tf!("{} feature line(s) created.", changes.len()).into_owned()
            }
            "EDITPROFILEGEOMETRY" => {
                let view = *req.objects[0].first().ok_or("no profile view")?;
                let [near, to] = req.points[..] else { return Err(crate::t!("No points given.").into_owned()) };
                let doc = &self.tabs[i].scene.session.document;
                let unread = || crate::t!("The profile view cannot be read.").into_owned();
                let data = arch(doc, view).ok_or_else(unread)?;
                let frame = data.profile_view_frame().ok_or_else(unread)?;
                let mut seen: Vec<u64> = data.decode().handles;
                seen.sort_unstable();
                seen.dedup();
                let away = |p: &Vector2| {
                    let at = frame.to_drawing(p.x, p.y);
                    (at.x - near.x).hypot(at.y - near.y)
                };
                let (profile, index, from, _) = seen
                    .into_iter()
                    .map(Handle::new)
                    .filter_map(|h| Some((h, arch(doc, h).filter(|a| a.dxf_name == "AECC_PROFILE")?)))
                    .flat_map(|(h, a)| crate::entities::civil_edit::movable_pvis(a).into_iter().enumerate().map(move |(k, p)| (h, k, p)))
                    .map(|(h, k, p)| (h, k, p, away(&p)))
                    .min_by(|a, b| a.3.total_cmp(&b.3))
                    .ok_or_else(|| crate::t!("The view shows no profile whose PVIs can be moved.").into_owned())?;
                let a = arch(doc, profile).ok_or_else(unread)?;
                let last = crate::entities::civil_edit::movable_pvis(a).len() - 1;
                // An end keeps its station however far aside the point is.
                let station = if index == 0 || index == last { from.x } else { frame.station_min + to.x - frame.origin.x };
                let to = Vector2::new(
                    req.value("station", station),
                    req.value("elevation", frame.elevation_min + (to.y - frame.origin.y) / frame.vertical_scale),
                );
                let (points, curves) = crate::entities::civil_edit::with_pvi_at(a, index, to).map_err(|e| e.to_string())?;
                // The pictures other programs saved of the views that show the profile follow it.
                let views: Vec<Handle> = doc
                    .entities()
                    .filter(|e| e.common().graphic_data.is_some())
                    .map(|e| e.common().handle)
                    .filter(|h| arch(doc, *h).is_some_and(|a| a.dxf_name == "AECC_PROFILE_VIEW" && a.decode().handles.contains(&profile.value())))
                    .collect();
                // Tried on a copy: a refusal leaves no undo step behind.
                c3d::set_profile_pvis(&mut doc.clone(), profile, &points, &curves).map_err(refused)?;
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                c3d::set_profile_pvis(doc, profile, &points, &curves).map_err(refused)?;
                for h in [profile].into_iter().chain(views) {
                    crate::scene::convert::tess::redraw_saved_picture(doc, h);
                    changes.push((h, ChangeKind::Modified));
                }
                crate::tf!("PVI moved from station {} to {}, elevation {}.", format!("{:.3}", from.x), format!("{:.3}", to.x), format!("{:.3}", to.y)).into_owned()
            }
            "EDITALIGNMENTGEOMETRY" => {
                let alignment = *req.objects[0].first().ok_or("no alignment")?;
                let [near, to] = req.points[..] else { return Err(crate::t!("No points given.").into_owned()) };
                let doc = &self.tabs[i].scene.session.document;
                let (mut points, curves) = arch(doc, alignment)
                    .and_then(crate::entities::civil_edit::alignment_points)
                    .ok_or_else(|| crate::t!("The alignment is not laid out by points: its geometry is not edited here.").into_owned())?;
                let away = |p: &Vector2| (p.x - near.x).hypot(p.y - near.y);
                let point = points.iter_mut().min_by(|a, b| away(a).total_cmp(&away(b))).ok_or("no points")?;
                *point = Vector2::new(to.x, to.y);
                // Tried on a copy: a refusal leaves no undo step behind.
                let mut tried = doc.clone();
                c3d::create::set_alignment_elements(&mut tried, alignment, &points, &curves).map_err(refused)?;
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                c3d::create::set_alignment_elements(doc, alignment, &points, &curves).map_err(refused)?;
                crate::scene::convert::tess::redraw_saved_picture(doc, alignment);
                changes.push((alignment, ChangeKind::Modified));
                crate::t!("PI moved.").into_owned()
            }
            "EDITFEATURELINE" => {
                let line = *req.objects[0].first().ok_or("no feature line")?;
                let mut vertices = feature_line_vertices(&self.tabs[i].scene.session.document, line).ok_or_else(|| crate::t!("The feature line cannot be read.").into_owned())?;
                if req.points.is_empty() {
                    return Err(crate::t!("No points given.").into_owned());
                }
                let delete = req.text("mode") == Some(crate::modules::civil::FEATURE_LINE_EDITS[1]);
                let apart = |v: &c3d::FeatureLineVertex, p: Vector3| (v.point.x - p.x).hypot(v.point.y - p.y);
                for p in &req.points {
                    let p = Vector3::new(p.x, p.y, p.z);
                    let nearest = (0..vertices.len()).min_by(|a, b| apart(&vertices[*a], p).total_cmp(&apart(&vertices[*b], p))).ok_or("no points")?;
                    if delete {
                        if vertices.len() <= 2 {
                            return Err(crate::t!("A feature line keeps at least two points.").into_owned());
                        }
                        vertices.remove(nearest);
                        continue;
                    }
                    // A point on one of the line's points sets its elevation; one beside a
                    // straight segment becomes an elevation point there.
                    if apart(&vertices[nearest], p) <= 1e-9 * (1.0 + p.x.abs().max(p.y.abs())) {
                        vertices[nearest].point.z = p.z;
                        continue;
                    }
                    let (k, t) = vertices
                        .windows(2)
                        .enumerate()
                        .filter(|(_, w)| w[0].bulge == 0.0)
                        .filter_map(|(k, w)| {
                            let (a, b) = (w[0].point, w[1].point);
                            let (dx, dy) = (b.x - a.x, b.y - a.y);
                            let t = ((p.x - a.x) * dx + (p.y - a.y) * dy) / (dx * dx + dy * dy);
                            let off = (p.x - a.x - t * dx).hypot(p.y - a.y - t * dy);
                            (t > 0.0 && t < 1.0).then_some((k, t, off))
                        })
                        .min_by(|a, b| a.2.total_cmp(&b.2))
                        .map(|(k, t, _)| (k, t))
                        .ok_or_else(|| crate::t!("The point is not beside a straight segment of the feature line.").into_owned())?;
                    let (a, b) = (vertices[k].point, vertices[k + 1].point);
                    let at = Vector3::new(a.x + t * (b.x - a.x), a.y + t * (b.y - a.y), p.z);
                    vertices.insert(k + 1, c3d::FeatureLineVertex { point: at, bulge: 0.0, elevation_point: true });
                }
                // The ends stay PIs.
                let n = vertices.len();
                vertices[0].elevation_point = false;
                vertices[n - 1].elevation_point = false;
                self.push_undo_snapshot(i, name);
                c3d::set_feature_line_vertices(&mut self.tabs[i].scene.session.document, line, &vertices).map_err(refused)?;
                // The site's container is written again: redraw everything.
                crate::t!("Feature line edited.").into_owned()
            }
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
            "CREATEPARCEL" => {
                let doc = &self.tabs[i].scene.session.document;
                // Each line or polyline: its vertices with their bulges, and whether it closes.
                let lines = req.objects[0]
                    .iter()
                    .filter_map(|h| doc.get_entity(*h))
                    .map(|e| {
                        let mut points = vertices(e)?;
                        let closed = points.len() > 3 && points.first().map(|p| (p.0.x, p.0.y)) == points.last().map(|p| (p.0.x, p.0.y));
                        if closed {
                            // A closed lot line closes back to its first vertex itself, with the
                            // last vertex's bulge.
                            points.pop();
                        }
                        Ok((points.iter().map(|p| (Vector2::new(p.0.x, p.0.y), p.1)).collect::<Vec<_>>(), closed))
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                let mut site = last_site(doc);
                let site_name = next_name(doc, "AECC_PARCEL", "Site");
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let mut parcels = 0;
                for (points, closed) in &lines {
                    let mut made = Vec::new();
                    add_on_site(doc, &mut site, &site_name, |doc, s| {
                        let (line, new) = c3d::add_lot_line(doc, s, points, *closed, layer)?;
                        made = new;
                        Ok(line)
                    })
                    .map_err(refused)?;
                    parcels += made.len();
                }
                // A crossing line changes earlier parcels too: redraw everything.
                crate::tf!("{} parcel(s) created.", parcels).into_owned()
            }
            "CREATEASSEMBLY" => {
                let at = *req.points.first().ok_or("no location")?;
                let pkgs = super::civil_packages::road();
                let sources = pkgs.iter().map(super::civil_packages::install).collect::<Result<Vec<_>, _>>()?;
                // The values set at the closing prompt; the package's defaults for the rest.
                let values: Vec<(String, c3d::pkt::PktValue)> = crate::modules::civil::ASSEMBLY_KEYS
                    .iter()
                    .filter_map(|k| req.values.get(k).map(|v| (k.to_string(), c3d::pkt::PktValue::Double(*v))))
                    .collect();
                let assembly = next_name(&self.tabs[i].scene.session.document, "AECC_ASSEMBLY", "Assembly");
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let h = c3d::add_assembly(doc, &assembly, Vector3::new(at.x, at.y, at.z), layer).map_err(refused)?;
                // Each side: the lane at the baseline, the shoulder on its outer point, the
                // side slope on the shoulder's.
                for (side, label) in [(c3d::pkt::PktSide::Right, "Right"), (c3d::pkt::PktSide::Left, "Left")] {
                    let mut parent = None;
                    for ((pkg, source), part) in pkgs.iter().zip(&sources).zip(["Lane", "Shoulder", "Side Slope"]) {
                        let name = format!("{part} {label}");
                        let made = match parent {
                            None => c3d::add_pkt_subassembly(doc, h, &name, source, pkg, side, &values, layer),
                            Some(p) => c3d::add_pkt_subassembly_on(doc, p, super::civil_packages::OUTER, &name, source, pkg, side, &values, layer),
                        };
                        parent = Some(made.map_err(refused)?);
                    }
                }
                crate::tf!("Assembly {} created.", assembly).into_owned()
            }
            "CREATECORRIDOR" => {
                let doc = &self.tabs[i].scene.session.document;
                let alignment = *req.objects[0].first().ok_or("no alignment")?;
                let assembly = *req.objects[1].first().ok_or("no assembly")?;
                let profile = newest_profile(doc, alignment).ok_or_else(|| crate::t!("The alignment has no profile.").into_owned())?;
                let corridor = next_name(doc, "AECC_CORRIDOR", "Corridor");
                let al = arch(doc, alignment).ok_or("no alignment")?;
                let start = al.alignment_start_station().ok_or("the alignment has no start station")?;
                let length = al.alignment_geometry_points().last().map(|g| g.distance).ok_or("the alignment has no length")?;
                // Each surface follows one link code, corrected to the top or the bottom links,
                // and is bounded by the corridor's extents.
                let codes: &[(&str, i32)] = match req.text("surfaces").unwrap_or(crate::modules::civil::CORRIDOR_SURFACES[0]) {
                    "Top" => &[("Top", 1)],
                    "Datum" => &[("Datum", 2)],
                    "Top and Datum" => &[("Top", 1), ("Datum", 2)],
                    _ => &[],
                };
                let surfaces: Vec<c3d::CorridorSurfaceDefinition> = codes
                    .iter()
                    .map(|(code, correction)| c3d::CorridorSurfaceDefinition {
                        name: format!("{corridor} - {code}"),
                        build: true,
                        link_codes: vec![(code.to_string(), true)],
                        feature_line_codes: Vec::new(),
                        overhang_correction: *correction,
                        // The writer gives the default style and material.
                        surface: 0,
                        style: 0,
                        render_material: 0,
                    })
                    .collect();
                let boundaries = surfaces
                    .iter()
                    .map(|s| c3d::CorridorBoundary {
                        surface: s.name.clone(),
                        name: "Corridor Extents".into(),
                        description: String::new(),
                        kind: CORRIDOR_EXTENTS,
                        corners: Vec::new(),
                        components: 0,
                    })
                    .collect();
                let region = c3d::CorridorRegion {
                    name: "Region (1)".into(),
                    assembly: assembly.value(),
                    start,
                    end: start + length,
                    frequency: c3d::RegionFrequency::default(),
                    targets: Vec::new(),
                };
                let baseline = c3d::CorridorBaseline {
                    name: "Baseline (1)".into(),
                    feature_line: 0,
                    alignment: alignment.value(),
                    profile: profile.value(),
                    regions: vec![region],
                    stations: Vec::new(),
                    built: false,
                };
                let geometry_lock = req.text("lock") == Some(crate::modules::civil::CORRIDOR_LOCKS[1]);
                let def = c3d::CorridorDefinition {
                    name: corridor.clone(),
                    surfaces,
                    boundaries,
                    baselines: vec![baseline],
                    geometry_lock,
                    ..c3d::CorridorDefinition::default()
                };
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let h = c3d::add_corridor_with(doc, &def, layer).map_err(refused)?;
                // A geometry lock writes the alignment again with an anchor at each region end.
                changes.push((alignment, ChangeKind::Modified));
                changes.push((h, ChangeKind::Added));
                crate::tf!("Corridor {} created; it is built when the corridor is rebuilt.", corridor).into_owned()
            }
            "CREATESAMPLELINES" => {
                let doc = &self.tabs[i].scene.session.document;
                let alignment = *req.objects[0].first().ok_or("no alignment")?;
                let a = arch(doc, alignment).ok_or("no alignment")?;
                let increment = req.value("increment", 20.0);
                let swath = req.value("swath", 20.0);
                if increment <= 0.0 || swath <= 0.0 {
                    return Err(crate::t!("The increment and the swath width must be positive.").into_owned());
                }
                let start = a.alignment_start_station().unwrap_or(0.0);
                let length: f64 = a
                    .alignment_pieces()
                    .iter()
                    .map(|(_, p)| p.windows(2).map(|w| w[0].distance(&w[1])).sum::<f64>())
                    .sum();
                let mut stations: Vec<f64> = (0..).map(|k| start + k as f64 * increment).take_while(|s| *s < start + length).collect();
                stations.push(start + length);
                let surfaces = req.objects[1].clone();
                let group = next_name(doc, "AECC_SAMPLE_LINE_GROUP", "SL Collection");
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let g = c3d::add_sample_line_group(doc, alignment, &group, layer).map_err(refused)?;
                changes.push((alignment, ChangeKind::Modified));
                changes.push((g, ChangeKind::Added));
                for (k, station) in stations.iter().enumerate() {
                    let h = c3d::add_sample_line(doc, g, &format!("SL-{}", k + 1), *station, swath, swath, layer).map_err(refused)?;
                    changes.push((h, ChangeKind::Added));
                }
                for s in &surfaces {
                    for h in c3d::add_sections(doc, g, *s).map_err(refused)? {
                        changes.push((h, ChangeKind::Added));
                    }
                }
                crate::tf!("Sample line group {} created with {} line(s).", group, stations.len()).into_owned()
            }
            "CREATESECTIONVIEWS" => {
                let doc = &self.tabs[i].scene.session.document;
                let group = *req.objects[0].first().ok_or("no sample line group")?;
                let at = *req.points.first().ok_or("no point")?;
                let group_name = arch(doc, group).and_then(|g| g.decode().strings.get(2).cloned()).unwrap_or_default();
                let lines: Vec<Handle> = arch(doc, group)
                    .ok_or("no sample line group")?
                    .typed_handles()
                    .iter()
                    .map(|r| Handle::new(r.0))
                    .filter(|h| arch(doc, *h).is_some_and(|a| a.dxf_name == "AECC_SAMPLE_LINE"))
                    .collect();
                if lines.is_empty() {
                    return Err(crate::t!("The group has no sample lines.").into_owned());
                }
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                // The group's own group plot when the codec writes one (lines with at most one
                // section, not sampled yet); otherwise a view per line.
                if let Ok(views) = c3d::add_section_view_group(doc, group, Vector2::new(at.x, at.y), layer) {
                    changes.push((group, ChangeKind::Modified));
                    changes.extend(lines.iter().map(|l| (*l, ChangeKind::Modified)));
                    changes.extend(views.iter().map(|v| (*v, ChangeKind::Added)));
                    let message = crate::tf!("{} section view(s) created.", views.len()).into_owned();
                    self.tabs[i].dirty = true;
                    self.tabs[i].scene.bump_entities(&changes);
                    return Ok(message);
                }
                // Five views a row, spaced by the first view's frame.
                const COLUMNS: usize = 5;
                const GAP: f64 = 20.0;
                let mut step = None;
                let mut failed = None;
                for (k, line) in lines.iter().enumerate() {
                    let (dx, dy) = step.unwrap_or((0.0, 0.0));
                    let origin = Vector2::new(at.x + (k % COLUMNS) as f64 * dx, at.y - (k / COLUMNS) as f64 * dy);
                    let view = format!("{group_name} - {}", k + 1);
                    match c3d::add_section_view(doc, *line, &view, origin, layer) {
                        Ok(h) => {
                            changes.push((*line, ChangeKind::Modified));
                            changes.push((h, ChangeKind::Added));
                            if step.is_none() {
                                let f = arch(doc, h).and_then(|a| a.section_view_frame()).ok_or("no section view frame")?;
                                let height = (f.elevation_max - f.elevation_min) * f.vertical_scale;
                                step = Some((f.offset_max - f.offset_min + GAP, height + GAP));
                            }
                        }
                        Err(e) => {
                            failed = Some(refused(e));
                            break;
                        }
                    }
                }
                let count = changes.len() / 2;
                match failed {
                    Some(error) if count == 0 => return Err(error),
                    Some(error) => format!("{} {error}", crate::tf!("{} section view(s) created.", count)),
                    None => crate::tf!("{} section view(s) created.", count).into_owned(),
                }
            }
            "CREATEINTERSECTION" => {
                let doc = &self.tabs[i].scene.session.document;
                let main = *req.objects[0].first().ok_or("no alignment")?;
                // The second step's selection keeps the main road picked before it.
                let other = *req.objects[1].iter().find(|h| **h != main).ok_or("no alignment")?;
                // The roads' newest profiles when both have one, else none.
                let (main_profile, other_profile) = newest_profile(doc, main).zip(newest_profile(doc, other)).unwrap_or((Handle::NULL, Handle::NULL));
                let width = req.value("offset_width", 0.0);
                if !(width >= 0.0) {
                    return Err(crate::t!("The offset width must be zero or more.").into_owned());
                }
                // With a width, the offset alignments of both roads, the actions that keep them
                // and the intersection's location label.
                let offsets = (width > 0.0).then_some(c3d::IntersectionOffsets { main_left: width, main_right: width, other_left: width, other_right: width });
                let intersection = next_name(doc, "AECC_INTERSECTION", "Intersection");
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                c3d::add_intersection_with(doc, &intersection, main, main_profile, other, other_profile, ["", ""], offsets, layer).map_err(refused)?;
                crate::tf!("Intersection {} created.", intersection).into_owned()
            }
            "CREATECURBRETURN" => {
                let doc = &self.tabs[i].scene.session.document;
                let first = *req.objects[0].first().ok_or("no alignment")?;
                // The second step's selection keeps the first road picked before it.
                let second = *req.objects[1].iter().find(|h| **h != first).ok_or("no alignment")?;
                let p = req.points.first().map(|p| Vector2::new(p.x, p.y)).ok_or("no point")?;
                let (radius, width, overlap) = (req.value("radius", 10.0), req.value("offset", 6.0), req.value("overlap", 5.0));
                // Each road's segment nearest the point: where it runs and which side the
                // point lies on.
                let nearest = |h: Handle| -> Option<(Vector2, Vector2)> {
                    arch(doc, h)?
                        .alignment_pieces()
                        .iter()
                        .flat_map(|(_, pts)| pts.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>())
                        .filter(|(a, b)| a.distance(b) > 0.0)
                        .min_by(|x, y| segment_distance(p, *x).total_cmp(&segment_distance(p, *y)))
                        .map(|(a, b)| (a, (b - a) * (1.0 / a.distance(&b))))
                };
                let not_found = || crate::t!("The roads cannot be solved.").into_owned();
                let ((a1, d1), (a2, d2)) = (nearest(first).ok_or_else(not_found)?, nearest(second).ok_or_else(not_found)?);
                let cross = |u: Vector2, v: Vector2| u.x * v.y - u.y * v.x;
                let den = cross(d1, d2);
                if den.abs() < 1e-12 {
                    return Err(crate::t!("The roads are parallel where the point lies.").into_owned());
                }
                // Where the two roads' lines meet.
                let junction = a1 + d1 * (cross(a2 - a1, d2) / den);
                let (along1, along2) = ((p - junction).dot(&d1), (p - junction).dot(&d2));
                // The curb return runs along its incoming road's stationing: the road whose
                // arm behind the junction bounds the corner.
                let (incoming, d_in, outgoing, d_out, forward) = if along1 < 0.0 {
                    (first, d1, second, d2, along2 > 0.0)
                } else if along2 < 0.0 {
                    (second, d2, first, d1, along1 > 0.0)
                } else {
                    return Err(crate::t!("The corner lies ahead of both roads; pick a corner behind one of them.").into_owned());
                };
                // Offsets are negative to the left of each road.
                let side = |d: Vector2| if cross(d, p - junction) > 0.0 { -width } else { width };
                let curb = next_name(doc, "AECC_ALIGNMENT", "Curb Return");
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let h = c3d::add_curb_return(doc, &curb, incoming, side(d_in), outgoing, side(d_out), forward, radius, (overlap, overlap), layer).map_err(refused)?;
                changes.push((h, ChangeKind::Added));
                crate::tf!("Curb return {} created.", curb).into_owned()
            }
            "CREATEPIPENETWORK" => {
                if req.points.is_empty() {
                    return Ok(String::new());
                }
                let structure_family = req.text("structure").map(str::to_owned);
                let pipe_family = req.text("pipe").map(str::to_owned);
                let network = next_name(&self.tabs[i].scene.session.document, "AECC_NETWORK", "Network");
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let h = c3d::add_pipe_network(doc, &network, layer).map_err(refused)?;
                // A structure at each point, a pipe between each two, connected at its ends.
                let mut structures = Vec::new();
                for p in &req.points {
                    let at = Vector3::new(p.x, p.y, p.z);
                    let s = match &structure_family {
                        Some(family) => c3d::add_structure_of_family(doc, h, family, at, 0.0),
                        None => c3d::add_structure(doc, h, at, 0.0),
                    };
                    structures.push(s.map_err(refused)?);
                }
                for (k, w) in req.points.windows(2).enumerate() {
                    let (a, b) = (Vector3::new(w[0].x, w[0].y, w[0].z), Vector3::new(w[1].x, w[1].y, w[1].z));
                    let pipe = match &pipe_family {
                        Some(family) => c3d::add_pipe_of_family(doc, h, family, a, b),
                        None => c3d::add_pipe(doc, h, a, b),
                    }
                    .map_err(refused)?;
                    c3d::connect_pipe(doc, pipe, Some(structures[k]), Some(structures[k + 1])).map_err(refused)?;
                }
                crate::tf!("Pipe network {} created with {} structure(s).", network, structures.len()).into_owned()
            }
            "CREATEPRESSURENETWORK" => {
                if req.points.len() < 2 {
                    return Err(crate::t!("A pressure network needs at least two points.").into_owned());
                }
                let size = req.text("pipe").map(str::to_owned);
                let network = next_name(&self.tabs[i].scene.session.document, "AECC_PRESSUREPIPES_NETWORK", "Pressure Network");
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let h = c3d::add_pressure_network(doc, &network, layer).map_err(refused)?;
                // A pipe between each two points, joined end to start.
                let mut previous = None;
                for w in req.points.windows(2) {
                    let (a, b) = (Vector3::new(w[0].x, w[0].y, w[0].z), Vector3::new(w[1].x, w[1].y, w[1].z));
                    let pipe = match &size {
                        Some(size) => c3d::add_pressure_pipe_of_size(doc, h, size, a, b, 0.0),
                        None => c3d::add_pressure_pipe(doc, h, a, b),
                    }
                    .map_err(refused)?;
                    if let Some(prev) = previous {
                        c3d::connect_pressure_parts(doc, prev, 1, pipe, 0).map_err(refused)?;
                    }
                    previous = Some(pipe);
                }
                crate::tf!("Pressure network {} created with {} pipe(s).", network, req.points.len() - 1).into_owned()
            }
            "ADDPRESSUREPART" => {
                let part = *req.objects[0].first().ok_or("no pressure part")?;
                let at = *req.points.first().ok_or("no point")?;
                let doc = &self.tabs[i].scene.session.document;
                // A pressure part's first reference is its network.
                let network = arch(doc, part)
                    .and_then(|a| a.typed_handles().first().map(|r| r.0))
                    .filter(|h| *h != 0)
                    .map(Handle::new)
                    .ok_or_else(|| crate::t!("The part names no pressure network.").into_owned())?;
                let description = match req.text("part") {
                    Some(d) => d.to_owned(),
                    None => c3d::pressure_part_descriptions()
                        .into_iter()
                        .find(|d| !d.starts_with("pipe-"))
                        .ok_or("no fitting")?
                        .to_owned(),
                };
                let rotation = req.value("rotation", 0.0).to_radians();
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let h = c3d::add_pressure_part(doc, network, &description, Vector3::new(at.x, at.y, at.z), rotation).map_err(refused)?;
                changes.push((network, ChangeKind::Modified));
                changes.push((h, ChangeKind::Added));
                crate::tf!("{} added.", description).into_owned()
            }
            "ADDNETWORKPARTPLANLABEL" => {
                let parts = req.objects[0].clone();
                if parts.is_empty() {
                    return Ok(String::new());
                }
                let doc = &self.tabs[i].scene.session.document;
                let mut plan = Vec::new();
                for part in parts {
                    let dxf = if civil_class(doc.get_entity(part).ok_or("no part")?) == Some("AECC_PIPE") { "AECC_PIPE_LABEL" } else { "AECC_STRUCTURE_LABEL" };
                    let (form, style) = network_label_form(doc, dxf).ok_or_else(|| no_label_form(dxf))?;
                    plan.push((part, dxf, form, style));
                }
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                for (part, dxf, form, style) in &plan {
                    let h = if *dxf == "AECC_PIPE_LABEL" {
                        c3d::add_pipe_label(doc, *part, *style, layer, form)
                    } else {
                        c3d::add_structure_label(doc, *part, *style, layer, form)
                    }
                    .map_err(refused)?;
                    changes.push((h, ChangeKind::Added));
                }
                crate::tf!("{} network label(s) added.", plan.len()).into_owned()
            }
            "ADDSPANNINGPIPEPLANLABEL" => {
                let pipe = *req.objects[0].first().ok_or("no pipe")?;
                let members: Vec<Handle> = req.objects[1].iter().copied().filter(|h| *h != pipe).collect();
                if members.is_empty() {
                    return Err(crate::t!("A spanning label needs at least one further pipe or structure.").into_owned());
                }
                let dxf = "AECC_SPANNING_PIPE_LABEL";
                let (form, style) = network_label_form(&self.tabs[i].scene.session.document, dxf).ok_or_else(|| no_label_form(dxf))?;
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let h = c3d::add_spanning_pipe_label(doc, pipe, &members, style, layer, &form).map_err(refused)?;
                changes.push((h, ChangeKind::Added));
                crate::t!("Spanning pipe label added.").into_owned()
            }
            "ADDNETWORKPARTPROFLABEL" => {
                let parts = req.objects[0].clone();
                let view = *req.objects[1].first().ok_or("no profile view")?;
                let doc = &self.tabs[i].scene.session.document;
                let mut plan = Vec::new();
                for drawn in parts {
                    // The pipe or structure the drawn part shows: the reference that names one.
                    let shown = arch(doc, drawn)
                        .map(|a| a.typed_handles())
                        .unwrap_or_default()
                        .into_iter()
                        .find_map(|r| doc.get_entity(Handle::new(r.0)).and_then(civil_class).filter(|c| matches!(*c, "AECC_PIPE" | "AECC_STRUCTURE")))
                        .ok_or_else(|| crate::t!("A selected part in the profile view shows no pipe or structure.").into_owned())?;
                    let dxf = if shown == "AECC_PIPE" { "AECC_PIPE_PROFILE_LABEL" } else { "AECC_STRUCTURE_PROFILE_LABEL" };
                    let (form, style) = network_label_form(doc, dxf).ok_or_else(|| no_label_form(dxf))?;
                    plan.push((drawn, dxf, form, style));
                }
                if plan.is_empty() {
                    return Ok(String::new());
                }
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                for (drawn, dxf, form, style) in &plan {
                    let h = if *dxf == "AECC_PIPE_PROFILE_LABEL" {
                        c3d::add_pipe_profile_label(doc, *drawn, view, *style, layer, form)
                    } else {
                        c3d::add_structure_profile_label(doc, *drawn, view, *style, layer, form)
                    }
                    .map_err(refused)?;
                    changes.push((h, ChangeKind::Added));
                }
                crate::tf!("{} network label(s) added.", plan.len()).into_owned()
            }
            "CREATESITE" => {
                let description = req.text("description").unwrap_or("").to_owned();
                let base = next_name(&self.tabs[i].scene.session.document, "AECC_PARCEL", "Site");
                let first = base.rsplit_once(' ').and_then(|(_, n)| n.parse::<usize>().ok()).unwrap_or(1);
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                // Site names are unique: count on when the counted name is taken.
                let mut k = first;
                let (site_name, site) = loop {
                    let candidate = if k == first { base.clone() } else { format!("Site {k}") };
                    match c3d::add_site(doc, &candidate, &description) {
                        Ok(h) => break (candidate, h),
                        Err(e) if k < 1000 && e.to_string().contains("exists") => k += 1,
                        Err(e) => return Err(refused(e)),
                    }
                };
                // The site joins the node of sites and brings its container: redraw everything.
                changes.push((site, ChangeKind::Added));
                crate::tf!("Site {} created.", site_name).into_owned()
            }
            "CREATESURVEYFIGURE" => {
                let doc = &self.tabs[i].scene.session.document;
                // Each closed polyline is the figure's traverse; the writer closes it itself.
                let paths = req.objects[0]
                    .iter()
                    .filter_map(|h| doc.get_entity(*h))
                    .map(|e| {
                        let mut points = vertices(e)?;
                        if points.len() > 1 && points.first().map(|p| (p.0.x, p.0.y)) == points.last().map(|p| (p.0.x, p.0.y)) {
                            points.pop();
                        }
                        if points.iter().any(|p| p.1 != 0.0) {
                            return Err(crate::t!("Survey figures of arcs are not written yet.").into_owned());
                        }
                        Ok(points.into_iter().map(|p| (p.0.x, p.0.y)).collect::<Vec<_>>())
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                let SurveyDatabase { display, style, face, site } = survey_database(doc)?;
                let first = next_name(doc, "AECC_SVFIGURE", "Figure");
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let base = first.rsplit_once(' ').and_then(|(_, n)| n.parse::<usize>().ok()).unwrap_or(1);
                let mut failed = None;
                for (k, points) in paths.iter().enumerate() {
                    let figure = format!("Figure {}", base + k);
                    match c3d::add_survey_figure(doc, face, display, style, &figure, &site, points, layer) {
                        Ok(h) => changes.push((h, ChangeKind::Added)),
                        Err(e) => {
                            failed = Some(refused(e));
                            break;
                        }
                    }
                }
                match failed {
                    Some(error) if changes.is_empty() => return Err(error),
                    Some(error) => format!("{} {error}", crate::tf!("{} survey figure(s) created.", changes.len())),
                    None => crate::tf!("{} survey figure(s) created.", changes.len()).into_owned(),
                }
            }
            "CREATEMASSHAULLINE" => {
                if req.points.is_empty() {
                    return Ok(String::new());
                }
                let group = *req.objects[0].first().ok_or("no sample line group")?;
                let doc = &self.tabs[i].scene.session.document;
                let style = first_object_of(doc, "AECC_MASS_HAUL_LINE_STYLE")
                    .ok_or_else(|| crate::t!("The drawing has no mass haul line style.").into_owned())?;
                let line = next_name(doc, "AECC_MASSHAULLINE", "Mass Haul Line");
                let free_haul = req.value("free_haul", 0.0);
                let mut curve: Vec<(f64, f64)> = req.points.iter().map(|p| (p.x, p.y)).collect();
                curve.sort_by(|a, b| a.0.total_cmp(&b.0));
                // The application numbers its lines' GUIDs; the drawing's count makes this one's.
                let n = doc
                    .entities()
                    .filter(|e| {
                        matches!(e, EntityType::Extended(x) if matches!(&x.data, document::entities::ExtendedEntityData::Civil(a) if a.dxf_name == "AECC_MASSHAULLINE"))
                    })
                    .count() as u128
                    + 1;
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let h = c3d::add_mass_haul_line(doc, group, style, &line, free_haul, &curve, n.to_be_bytes(), layer).map_err(refused)?;
                changes.push((h, ChangeKind::Added));
                crate::tf!("Mass haul line {} created with {} point(s).", line, curve.len()).into_owned()
            }
            "ADDALIGNMENTLABELGROUP" => {
                let alignment = *req.objects[0].first().ok_or("no alignment")?;
                let doc = &self.tabs[i].scene.session.document;
                let increment = req.value("increment", 25.0);
                if increment <= 0.0 {
                    return Err(crate::t!("The increment must be positive.").into_owned());
                }
                let a = arch(doc, alignment).ok_or("no alignment")?;
                let start = a.alignment_start_station().unwrap_or(0.0);
                let length: f64 = a.alignment_pieces().iter().map(|(_, p)| p.windows(2).map(|w| w[0].distance(&w[1])).sum::<f64>()).sum();
                let kind = match req.text("kind").unwrap_or(crate::modules::civil::ALIGNMENT_LABEL_GROUPS[0]) {
                    "Minor stations" => c3d::AlignmentLabelGroupKind::MinorStation,
                    "Geometry points" => c3d::AlignmentLabelGroupKind::GeomPoint,
                    _ => c3d::AlignmentLabelGroupKind::Station,
                };
                let group = alignment_label_group(kind, start, length, increment, a)
                    .ok_or_else(|| crate::t!("The alignment cannot be solved.").into_owned())?;
                let label = a.decode().strings.get(3).cloned().unwrap_or_else(|| "the alignment".into());
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let style = match first_object_of(doc, "AECC_LABEL_COLLECTOR_STYLE") {
                    Some(h) => h,
                    None => c3d::add_point_label_style(doc, "Label Group", |_| {}).map_err(refused)?,
                };
                let h = c3d::add_alignment_label_group(doc, alignment, style, layer, &group).map_err(refused)?;
                changes.push((alignment, ChangeKind::Modified));
                changes.push((h, ChangeKind::Added));
                crate::tf!("Label group added to {}.", label).into_owned()
            }
            "ADDPROFILELABELGROUP" => {
                let profile = *req.objects[0].first().ok_or("no profile")?;
                let view = *req.objects[1].first().ok_or("no profile view")?;
                let kind = req.text("kind").unwrap_or(crate::modules::civil::PROFILE_LABEL_GROUPS[2]);
                use c3d::{CurveKind, StationLabelGroupKind};
                let (curve, station) = match kind {
                    "Sag curves" => (Some(CurveKind::Sag), None),
                    "Crest curves" => (Some(CurveKind::Crest), None),
                    "Minor stations" => (None, Some(StationLabelGroupKind::MinorStation)),
                    "Horizontal geometry points" => (None, Some(StationLabelGroupKind::HAGeomPoint)),
                    _ => (None, Some(StationLabelGroupKind::Station)),
                };
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let style = match first_object_of(doc, "AECC_LABEL_COLLECTOR_STYLE") {
                    Some(h) => h,
                    None => c3d::add_point_label_style(doc, "Label Group", |_| {}).map_err(refused)?,
                };
                // The corpus's create form: the group's settings and class run, the
                // application fills the labels when it regenerates the view.
                let h = match (curve, station) {
                    (Some(kind), _) => c3d::add_valignment_curve_label_group(doc, profile, style, view, layer, &c3d::CurveLabelGroup::new(kind)),
                    (_, Some(kind)) => c3d::add_valignment_station_label_group(doc, profile, style, view, layer, &c3d::StationLabelGroup::new(kind)),
                    _ => unreachable!("one kind is set"),
                }
                .map_err(refused)?;
                changes.extend([(profile, ChangeKind::Modified), (view, ChangeKind::Modified), (h, ChangeKind::Added)]);
                crate::t!("Profile label group added.").into_owned()
            }
            "ADDSECTIONBAND" => {
                let view = *req.objects[0].first().ok_or("no section view")?;
                let doc = &self.tabs[i].scene.session.document;
                let frame = arch(doc, view).and_then(|a| a.section_view_frame());
                // The corpus's band: the start edge, the offset-0 label, the offsets (the
                // view's own when its frame reads), the end edge.
                let edge = |mark: u32| c3d::SectionDataBandLabel {
                    keys: vec![(mark, c3d::BandKeyValue::Byte(1)), (0x0101_5013, c3d::BandKeyValue::Long(1))],
                    run: 0xA001,
                    ids: vec![0x0101_5013, 0x0202_C012, 0x0302_C108, 0x0302_C109],
                };
                let offset = |o: f64| c3d::SectionDataBandLabel {
                    keys: vec![(0x0202_C012, c3d::BandKeyValue::Double(o)), (0x0101_5013, c3d::BandKeyValue::Long(1))],
                    run: 0xA001,
                    ids: vec![0x0101_5013, 0x0202_C012, 0x0302_C108, 0x0302_C109],
                };
                let mut labels = vec![
                    edge(0x0302_C108),
                    c3d::SectionDataBandLabel { keys: vec![(0x0101_5013, c3d::BandKeyValue::Long(1))], run: 0xA003, ids: vec![0x0101_5013] },
                ];
                if let Some(f) = frame {
                    for o in [f.offset_min, f.offset_max] {
                        if labels.iter().all(|l| l.keys.first().map(|(k, _)| *k) != Some(0x0202_C012) || l.keys.iter().any(|(k, v)| matches!((k, v), (0x0202_C012, c3d::BandKeyValue::Double(x)) if *x == o))) {
                            labels.push(offset(o));
                        }
                    }
                }
                labels.push(edge(0x0302_C109));
                let group = c3d::SectionDataBandGroup { labels, words: (69, 1), doubles: [0.0, 0.0, 0.0, 1.0 / 6.0], stagger: 0, range: (7, 0.0, 0.0), band: 1, guid: [0; 16] };
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let h = c3d::add_section_data_band_label_group(doc, view, layer, &group).map_err(refused)?;
                changes.push((view, ChangeKind::Modified));
                changes.push((h, ChangeKind::Added));
                crate::t!("Section data band added.").into_owned()
            }
            "ADDSEGMENTLABEL" => {
                let target = *req.objects[0].first().ok_or("no feature line")?;
                let doc = &self.tabs[i].scene.session.document;
                // The record's form rides the drawing's own general segment label: its
                // scaffold runs and anchor doubles carried verbatim.
                let (scaffold, anchors) = doc
                    .entities()
                    .find_map(|e| match e {
                        EntityType::Extended(x) => match &x.data {
                            document::entities::ExtendedEntityData::Civil(a) if a.dxf_name == "AECC_GENERAL_SEGMENT_LABEL" => {
                                match a.general_segment_body()? {
                                    c3d::GeneralSegmentBody::Attached(body) => Some((body.scaffold, body.anchors)),
                                    _ => None,
                                }
                            }
                            _ => None,
                        },
                        _ => None,
                    })
                    .ok_or_else(|| crate::t!("The drawing has no general segment label to carry the label's form.").into_owned())?;
                let station = req.value("station", 0.0);
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let (style, alt) = collector_styles(doc).map_err(refused)?;
                let h = c3d::add_general_segment_label(doc, target, c3d::GeneralSegmentPosition::Station(station), anchors, style, alt, layer, &scaffold).map_err(refused)?;
                changes.push((target, ChangeKind::Modified));
                changes.push((h, ChangeKind::Added));
                crate::t!("Segment label added.").into_owned()
            }
            "ADDPARCELSEGMENTLABEL" => {
                let labeled = *req.objects[0].first().ok_or("no lot line")?;
                let at = *req.points.first().ok_or("no point")?;
                let segment = req.value("segment", 0.0);
                if segment < 0.0 || segment.fract() != 0.0 {
                    return Err(crate::t!("The segment must be a whole number from 0.").into_owned());
                }
                let fraction = req.value("fraction", 0.5);
                if !(0.0..1.0).contains(&fraction) {
                    return Err(crate::t!("The fraction along the segment must be from 0 and below 1.").into_owned());
                }
                self.push_undo_snapshot(i, name);
                let doc = &mut self.tabs[i].scene.session.document;
                let (style, alt) = collector_styles(doc).map_err(refused)?;
                let h = c3d::add_parcel_segment_label(doc, labeled, style, alt, segment as usize, fraction, (at.x, at.y), layer).map_err(refused)?;
                changes.push((labeled, ChangeKind::Modified));
                changes.push((h, ChangeKind::Added));
                crate::t!("Parcel segment label added.").into_owned()
            }
            _ => return Err(crate::t!("Unknown civil command.").into_owned()),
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
                notes
            }
            Outcome::KeptBuilt { notes } => {
                lines.push(crate::tf!("Corridor {} keeps the sections the drawing holds: rebuilding it here would lose some of them.", name).into_owned());
                notes
            }
        };
        let mut said: Vec<std::borrow::Cow<'static, str>> = Vec::new();
        for note in notes {
            let text = match note {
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
