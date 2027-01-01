//! Rebuilds a Civil 3D corridor from what its record defines: reads the
//! baselines, profiles and assemblies out of the drawing and hands them to
//! `ocs_corridor`. Nothing is written to the drawing: what a rebuild draws
//! is kept with the drawing's session (see [`Rebuilds`]) until it is closed,
//! and goes into the copy a save writes (see [`super::corridor_write`]).
//!
//! Each subassembly takes the shape its own record stores, so stock and
//! third-party subassemblies are built without the program that made them.
//! What a target or a superelevation changes in it follows from the shape
//! and from the parameters stored with it (see [`fitting`]); a subassembly
//! whose change cannot be told keeps the assembly's shape, and [`Note`]
//! says so.

pub(super) use crate::entities::civil::arch_of as civil;
use std::hash::{Hash, Hasher};
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex, Weak};

use document::classes::ToolsetEntity;
use document::classes::aec::civil::{
    self as c3d, AlignmentPiece, CivilKind, CurveStations, ProfilePiece, SubassemblyShape, TinSurface,
};
use document::entities::ExtendedEntityData;
use document::{Document, EntityType, Handle};
use ocs_corridor::{
    fit::{strip_edges, Between, Face, NoSlope, Reach, Slopes, Step},
    Assembly, Baseline, BuiltRegion, CurveSpacing, Error, Fit, Frequency, Link, Node, Path,
    PathPiece, PieceKind, Placed, Point, Profile, Pvi, Region, Shape, Site,
};

use super::corridor_crossfall::{self as crossfall, Crossfall};
use super::corridor_site::Ground;
use super::corridor_surface::Built;

/// Something a rebuild left out, so its result can differ from the host
/// application's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// A subassembly of the region (baseline, region, subassembly) has
    /// targets that are not followed.
    Targets(usize, usize, u64),
    /// A line that a subassembly of the region (baseline, region,
    /// subassembly) follows is not at every section: at the others it keeps
    /// the assembly's shape, or the slope it takes besides.
    Short(usize, usize, u64),
    /// A subassembly of the region (baseline, region, subassembly) takes
    /// the alignment's superelevation, which is not applied to it.
    Superelevation(usize, usize, u64),
    /// The critical stations of the baseline's superelevation cannot be told
    /// and are missing.
    CriticalStations(usize),
    /// The baseline's profile has a curve that is no symmetric parabola and
    /// is followed by its points.
    ProfileCurve(usize),
    /// At some sections the two strings a subassembly of the region
    /// (baseline, region, subassembly) carries on from give no slope: the
    /// string named does not reach them or has no levels, or, with none
    /// named, the two cross too near each other. Those sections keep the
    /// assembly's own slope.
    Crossfall(usize, usize, u64, Option<u64>),
    /// A subassembly of the region (baseline, region, subassembly) is to
    /// carry on from two strings, but it is no strip, or takes a surface
    /// target: it keeps the assembly's shape.
    CrossfallUnused(usize, usize, u64),
}

impl Note {
    /// Whether the rebuild left out something it does not follow. A line
    /// that ends is followed as far as it goes.
    pub fn loses(&self) -> bool {
        !matches!(self, Self::Short(..) | Self::Crossfall(..))
    }
}

/// One baseline as rebuilt.
#[derive(Debug, Clone, PartialEq)]
pub struct RebuiltBaseline {
    pub baseline: Baseline,
    pub regions: Vec<BuiltRegion>,
}

/// A corridor as rebuilt.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rebuilt {
    pub baselines: Vec<RebuiltBaseline>,
    pub notes: Vec<Note>,
}

fn refuse(message: impl Into<String>) -> Error {
    Error(message.into())
}

/// The alignment by station.
pub fn path(alignment: &ToolsetEntity) -> Result<Path, Error> {
    path_and_gap(alignment).map(|(path, _)| path)
}

/// The alignment by station, as far as it is drawn without a break, and
/// whether a part that is not drawn follows that (nothing past it may be
/// built). A part not drawn before the first drawn piece moves the
/// stations on by its stored length; with no length stored, the stations
/// are not known.
fn path_and_gap(alignment: &ToolsetEntity) -> Result<(Path, bool), Error> {
    let mut start = alignment
        .alignment_start_station()
        .ok_or_else(|| refuse("the alignment has no start station"))?;
    let marks = alignment.alignment_geometry_points();
    let pieces = alignment.alignment_pieces_with_curvature();
    let drawn: Vec<_> = pieces.iter().filter(|(_, _, p)| p.len() >= 2).cloned().collect();
    let gaps = super::alignment_gaps::gaps(alignment, &drawn);
    if let Some(first) = gaps.first().filter(|g| g.after.is_none()) {
        start += first
            .length
            .ok_or_else(|| refuse("the alignment's start is not drawn and its length is not stored: its stations are not known"))?;
    }
    let gap_after = gaps.iter().any(|g| g.after.is_some());
    // Pieces of a second run follow a gap: a baseline is the first run.
    let pieces = pieces
        .into_iter()
        .zip(marks.windows(2))
        .map(|((kind, curvature, points), ends)| PathPiece {
            kind: match kind {
                AlignmentPiece::Line => PieceKind::Line,
                AlignmentPiece::Curve => PieceKind::Curve,
                AlignmentPiece::Spiral => PieceKind::Spiral,
            },
            curvature,
            points: points.iter().map(|p| [p.x, p.y]).collect(),
            length: ends[1].distance - ends[0].distance,
        })
        .collect();
    Ok((Path::new(start, pieces)?, gap_after))
}

/// The profile by station, and whether its vertical curves are all
/// symmetric parabolas.
pub fn profile(data: &ToolsetEntity) -> Result<(Profile, bool), Error> {
    let exact = !data.profile_pieces().iter().any(|(kind, _)| {
        matches!(
            kind,
            ProfilePiece::AsymmetricParabola | ProfilePiece::Circular
        )
    });
    let pvis = data.profile_pvis();
    let vertices: Vec<Pvi> = if exact && pvis.len() > 1 {
        pvis.iter()
            .map(|p| Pvi {
                station: p.point.x,
                elevation: p.point.y,
                curve: p.curve_length,
            })
            .collect()
    } else {
        let mut points: Vec<Pvi> = data
            .profile_polylines()
            .into_iter()
            .next()
            .unwrap_or_default()
            .iter()
            .map(|p| Pvi {
                station: p.x,
                elevation: p.y,
                curve: 0.0,
            })
            .collect();
        points.dedup_by(|b, a| b.station <= a.station);
        points
    };
    if vertices.len() < 2 {
        return Err(refuse("the profile has no elevations"));
    }
    Ok((Profile::new(vertices)?, exact))
}

fn shape(stored: &SubassemblyShape) -> Shape {
    let codes = |list: &[Vec<String>], i: usize| list.get(i).cloned().unwrap_or_default();
    let members = |lists: &[Vec<u32>], names: &[Vec<String>]| {
        lists
            .iter()
            .enumerate()
            .map(|(i, m)| Link {
                members: m.iter().map(|x| *x as usize).collect(),
                codes: codes(names, i),
            })
            .collect()
    };
    Shape {
        points: stored
            .points
            .iter()
            .enumerate()
            .map(|(i, p)| Point {
                offset: p.x,
                elevation: p.y,
                codes: codes(&stored.point_codes, i),
            })
            .collect(),
        links: members(&stored.links, &stored.link_codes),
        areas: members(&stored.areas, &stored.area_codes),
    }
}

/// The assembly `handle` with its subassemblies' stored shapes, each parent
/// before what hangs on it.
pub fn assembly(document: &Document, handle: u64) -> Result<Assembly, Error> {
    let data = civil(document, handle, CivilKind::Assembly)
        .ok_or_else(|| refuse("a region's assembly is not in the drawing"))?;
    let mut left = data
        .assembly_layout()
        .ok_or_else(|| refuse("a region's assembly cannot be read"))?
        .attachments;
    let mut nodes: Vec<Node> = Vec::with_capacity(left.len());
    while !left.is_empty() {
        let before = left.len();
        let mut waiting = Vec::new();
        for a in left {
            let parent = match a.parent {
                0 => None,
                p => match nodes.iter().position(|n| n.key == p) {
                    Some(at) => Some((at, a.point as usize)),
                    None => {
                        waiting.push(a);
                        continue;
                    }
                },
            };
            let stored = civil(document, a.subassembly, CivilKind::Subassembly)
                .and_then(|s| s.subassembly_shape())
                .ok_or_else(|| refuse("a subassembly's shape cannot be read"))?;
            nodes.push(Node {
                key: a.subassembly,
                parent,
                shape: shape(&stored),
                fit: None,
            });
        }
        if waiting.len() == before {
            return Err(refuse(
                "a subassembly hangs on one its assembly does not hold",
            ));
        }
        left = waiting;
    }
    Ok(Assembly { nodes })
}

fn frequency(f: &c3d::RegionFrequency) -> Frequency {
    Frequency {
        tangents: f.along_tangents,
        curves: f.along_curves,
        spirals: f.along_spirals,
        profile_curves: f.along_profile_curves,
        curve_spacing: match f.curves {
            CurveStations::AtIncrement => CurveSpacing::Increment,
            CurveStations::ByCurvature => CurveSpacing::MidOrdinate(f.curve_mid_ordinate),
            CurveStations::Both => CurveSpacing::Both(f.curve_mid_ordinate),
        },
        horizontal_geometry: f.at_horizontal_geometry_points,
        profile_geometry: f.at_profile_geometry_points,
        profile_high_low: f.at_profile_high_low_points,
    }
}

/// The critical stations of the alignment's superelevation with their cross
/// slopes: each is kept as a distance from the start or the end of the
/// element it names. `None` when those cannot be told: superelevation this
/// reader does not know, or elements that are not one piece each (a curve
/// with its spirals).
fn superelevation(alignment: &ToolsetEntity, path: &Path) -> Option<Vec<(f64, [f64; 8])>> {
    let curves = alignment.alignment_superelevation()?;
    if curves.is_empty() {
        return Some(Vec::new());
    }
    let elements = alignment.alignment_elements()?;
    let mut order = Vec::with_capacity(elements.len());
    let mut next = elements.iter().find(|e| e.previous == 0);
    while let Some(e) = next.filter(|_| order.len() < elements.len()) {
        order.push(e.id);
        next = elements.iter().find(|n| n.id == e.next);
    }
    let ranges: Vec<(f64, f64)> = path.ranges().map(|r| (r.2, r.3)).collect();
    if ranges.len() != order.len() {
        return None;
    }
    let mut out = Vec::new();
    for c in &curves {
        let (from, to) = ranges[order.iter().position(|id| *id == c.element)?];
        out.extend(
            c.stations
                .iter()
                .map(|s| (s.offset + if s.ending { to } else { from }, s.slopes)),
        );
    }
    Some(out)
}

/// The cross slopes in the order a critical station keeps them, as the
/// subassemblies' `UseSuperelevation` parameter names them.
const CROSS_SLOPES: [&str; 8] = [
    "LeftOutsideLane",
    "LeftInsideLane",
    "RightOutsideLane",
    "RightInsideLane",
    "LeftOutsideShoulder",
    "LeftInsideShoulder",
    "RightOutsideShoulder",
    "RightInsideShoulder",
];

/// A subassembly's parameters by name.
struct Parameters(Vec<c3d::Parameter>);

impl Parameters {
    fn number(&self, name: &str) -> Option<f64> {
        match self.0.iter().find(|p| p.name == name)?.value {
            c3d::ParameterValue::Double(v) => Some(v),
            c3d::ParameterValue::Integer(v) => Some(f64::from(v)),
            c3d::ParameterValue::Text(_) => None,
        }
    }

    /// The name of the choice an integer parameter is set to.
    fn choice(p: &c3d::Parameter) -> Option<&str> {
        let c3d::ParameterValue::Integer(v) = p.value else {
            return None;
        };
        p.choices.iter().find(|c| c.2 == v).map(|c| c.0.as_str())
    }

    /// The cross slope the subassembly takes from the superelevation.
    fn cross_slope(&self) -> Option<usize> {
        self.0
            .iter()
            .filter(|p| p.name.starts_with("UseSuperelevation"))
            .find_map(|p| CROSS_SLOPES.iter().position(|n| Some(*n) == Self::choice(p)))
    }

    /// Whether a slope is set to follow the lanes' (`LO` low side, `LI`).
    fn follows_lanes(&self) -> bool {
        self.0
            .iter()
            .any(|p| p.name.contains("SlopeMethod") && matches!(Self::choice(p), Some("LO" | "LI")))
    }
}

/// `CorteBanDir-7` is `CorteBanDir-`, numbered 7.
fn numbered(code: &str) -> Option<(&str, u32)> {
    let stem = code.trim_end_matches(|c: char| c.is_ascii_digit());
    code[stem.len()..].parse().ok().map(|n| (stem, n))
}

/// A slope of one gradient up or down to the ground (`BasicSideSlope…`,
/// `DaylightMaxWidth`): cut and fill slopes within a width.
fn plain_slopes(p: &Parameters, shape: &Shape, side: f64) -> Option<Vec<Face>> {
    let (cut, fill) = (p.number("CutSlope")?, p.number("FillSlope")?);
    let width = p.number("MaxWidth").filter(|w| *w > 0.0)?;
    if p.number("RoundingOption").is_some_and(|r| r != 0.0) || side == 0.0 {
        return None;
    }
    let hinge = shape.points.first()?.codes.first()?.clone();
    let face = |up: bool, slope: f64| {
        let kind = if up { "Cut" } else { "Fill" };
        let end = format!("Daylight_{kind}");
        Face {
            cut: up,
            start: vec![hinge.clone(), format!("{hinge}_{kind}")],
            berm: None,
            slopes: vec![(
                Step {
                    run: width,
                    rise: width * if up { slope } else { -slope },
                    point: Vec::new(),
                    link: ["Top", "Daylight", &end, "Datum"].map(String::from).to_vec(),
                },
                vec!["Daylight".into(), end],
                None,
            )],
        }
    };
    (cut > 0.0 && fill > 0.0).then(|| vec![face(true, cut), face(false, fill)])
}

/// A berm, then slopes of a height each with a bench between them, up or
/// down as the assembly draws it (road departments' subassemblies with the
/// parameters `AlturaTalude_n`, `DeclividadeTalude_n`, `LarguraBanqueta_n`
/// and `DeclividadeBanqueta_n`; a slope is rise over run).
fn benched_slopes(p: &Parameters, shape: &Shape, side: f64) -> Option<Vec<Face>> {
    let (berm, fall) = (p.number("LarguraBerma")?, p.number("DeclividadeBerma")?);
    let [_, toe, top, bench, last] = &shape.points[..] else {
        return None;
    };
    let cut = top.elevation > toe.elevation;
    let up = if cut { 1.0 } else { -1.0 };
    let link = |n: usize| shape.links.get(n).map(|l| l.codes.clone()).unwrap_or_default();
    // The codes are numbered on from the first point's.
    let count = numbered(toe.codes.first()?)?.1;
    let code = |like: &Point, n: usize| -> Option<String> {
        let (stem, _) = numbered(like.codes.first()?)?;
        Some(format!("{stem}{}", count + u32::try_from(n).ok()?))
    };
    let mut slopes = Vec::new();
    for n in 1.. {
        let Some(height) = p.number(&format!("AlturaTalude_{n}")) else {
            break;
        };
        let slope = p.number(&format!("DeclividadeTalude_{n}")).filter(|s| *s > 0.0)?;
        let run = p.number(&format!("LarguraBanqueta_{n}"))?;
        let fall = p.number(&format!("DeclividadeBanqueta_{n}"))?;
        let at = 2 * n - 1;
        slopes.push((
            Step {
                run: height / slope,
                rise: height * up,
                point: vec![code(top, at)?],
                link: link(1),
            },
            vec!["Daylight".into(), code(last, at)?],
            Some(Step {
                run,
                rise: run * fall,
                point: vec![code(bench, at + 1)?],
                link: link(2),
            }),
        ));
    }
    let start = shape.points[0].codes.clone();
    (side != 0.0 && !slopes.is_empty()).then(|| {
        vec![Face {
            cut,
            start,
            berm: Some(Step {
                run: berm,
                rise: berm * fall,
                point: toe.codes.clone(),
                link: link(0),
            }),
            slopes,
        }]
    })
}

/// Whether a rebuild follows a width or an elevation target of the
/// subassembly `part`, and a surface target of it.
pub(super) fn takes(part: &ToolsetEntity) -> (bool, bool) {
    let Some(shape) = part.subassembly_shape().map(|s| shape(&s)) else {
        return (false, false);
    };
    let p = Parameters(part.subassembly_parameters().unwrap_or_default());
    let side = shape.points.last().map_or(0.0, |q| if q.offset < 0.0 { -1.0 } else { 1.0 });
    let link = shape.points.len() == 2 && p.number("Offset").is_some() && p.number("Link Slope").is_some();
    let surface = link || plain_slopes(&p, &shape, side).is_some() || benched_slopes(&p, &shape, side).is_some();
    (!surface && strip_edges(&shape).is_some(), surface)
}

/// What changes a subassembly along the road, and what of it cannot be
/// followed: (its targets, its superelevation).
fn fitting(
    part: &ToolsetEntity,
    shape: &Shape,
    targets: &[&c3d::RegionTarget],
    tilt: Option<&[(f64, [f64; 8])]>,
    strings: Option<[u64; 2]>,
    ground: &mut Ground<'_>,
) -> (Option<Fit>, bool, bool) {
    let p = Parameters(part.subassembly_parameters().unwrap_or_default());
    let superelevated = tilt.is_none_or(|t| !t.is_empty());
    let cross = p.cross_slope().filter(|_| superelevated);
    let mut left_tilt = superelevated && (cross.is_some() || p.follows_lanes());
    let of = |kind: c3d::TargetKind| {
        let mut list = targets.iter().filter(move |t| t.kind == kind && !t.objects.is_empty());
        (list.next().copied(), list.next().is_some())
    };
    let ((surface, surfaces), (line, lines)) =
        (of(c3d::TargetKind::Surface), of(c3d::TargetKind::Offset));
    let (level, levels) = of(c3d::TargetKind::Elevation);
    if surfaces || lines || levels || level.is_some_and(|t| surface.is_some() || !t.objects.iter().all(|o| ground.level_line(*o))) {
        return (None, true, left_tilt);
    }
    let reach = match line {
        Some(t) if !t.objects.iter().all(|o| ground.line(*o)) => return (None, true, left_tilt),
        t => t.map(|t| Reach {
            lines: t.objects.clone(),
            // The option the codec names the farthest is the nearest
            // (measured: of the lines a section crosses, every built
            // section with it set runs to the nearest).
            farthest: !t.farthest,
        }),
    };
    let Some(surface) = surface else {
        if strip_edges(shape).is_none() {
            return (None, reach.is_some() || level.is_some(), left_tilt);
        }
        // Several lines are told apart as those of a width are.
        let level = level.map(|t| Reach { lines: t.objects.clone(), farthest: !t.farthest });
        let slope = cross.zip(tilt).map(|(c, t)| Slopes::new(t.iter().map(|(s, v)| (*s, v[c])).collect()));
        // Two strings take the place of the superelevation.
        left_tilt &= slope.is_none() && strings.is_none();
        let between = strings.map(|lines| Between { lines });
        let fit = (slope.is_some() || reach.is_some() || level.is_some() || between.is_some()).then_some(Fit::Strip { slope, reach, level, between });
        return (fit, false, left_tilt);
    };
    let on = match surface.objects[..] {
        [on] if ground.surface(on) => on,
        _ => return (None, true, left_tilt),
    };
    let side = shape.points.last().map_or(0.0, |q| if q.offset < 0.0 { -1.0 } else { 1.0 });
    let link = p.number("Offset").zip(p.number("Link Slope")).filter(|_| shape.points.len() == 2);
    if let Some((offset, slope)) = link {
        let fit = Fit::ToSurface {
            surface: on,
            reach,
            offset,
            slope,
        };
        return (Some(fit), false, left_tilt);
    }
    let faces = plain_slopes(&p, shape, side).or_else(|| benched_slopes(&p, shape, side));
    match faces.filter(|_| reach.is_none()) {
        Some(faces) => {
            let fit = Fit::Daylight {
                surface: on,
                side,
                faces,
                start: shape.points[0].codes.clone(),
            };
            (Some(fit), false, left_tilt)
        }
        None => (None, true, left_tilt),
    }
}

/// Whether a line `fit` follows is missing at some section of `made`.
fn is_short(fit: &Fit, path: &Path, made: &BuiltRegion, site: &dyn Site) -> bool {
    let (reach, level) = match fit {
        Fit::Strip { reach, level, .. } => (reach, level),
        Fit::ToSurface { reach, .. } => (reach, &None),
        Fit::Daylight { .. } => return false,
    };
    let places = || made.sections.iter().filter_map(|s| path.at(s.station));
    let missing = |lines: &Option<Reach>, on: &dyn Fn(u64, &Placed) -> bool| {
        lines.as_ref().is_some_and(|l| places().any(|at| !l.lines.iter().any(|h| on(*h, &at))))
    };
    missing(reach, &|h, at| !site.offsets(h, at).is_empty()) || missing(level, &|h, at| !site.levels(h, at).is_empty())
}

/// Why the two strings of the subassembly `node` gave no slope at some
/// sections of `made`, each reason once.
fn no_slope(node: &Node, path: &Path, made: &BuiltRegion, site: &dyn Site) -> Vec<NoSlope> {
    let Some(Fit::Strip { between: Some(between), .. }) = &node.fit else {
        return Vec::new();
    };
    let Some((_, pairs)) = strip_edges(&node.shape) else {
        return Vec::new();
    };
    let Some(&(_, inner)) = pairs.first() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for s in &made.sections {
        let (Some(at), Some(part)) = (path.at(s.station), s.subassemblies.iter().find(|p| p.key == node.key)) else {
            continue;
        };
        let Some(from) = part.shape.points.get(inner).map(|p| p.offset) else {
            continue;
        };
        if let Err(why) = between.slope(site, &at, from) {
            if !out.contains(&why) {
                out.push(why);
            }
        }
    }
    out
}

/// Works out the corridor `data` again from its definition.
pub fn rebuild(document: &Document, data: &ToolsetEntity) -> Result<Rebuilt, Error> {
    let definition = super::civil::corridor_read(data)
        .0
        .ok_or_else(|| refuse("the corridor's definition cannot be read"))?;
    rebuild_defined(document, &definition, &crossfalls(document, data))
}

/// The crossfall rules kept beside the corridor `data` of the drawing: none
/// for a record that is not the drawing's own, such as a copy of one.
fn crossfalls(document: &Document, data: &ToolsetEntity) -> Vec<Crossfall> {
    let own = |e: &&EntityType| matches!(e, EntityType::Extended(x) if matches!(&x.data, ExtendedEntityData::Civil(d) if std::ptr::eq(d, data)));
    document.entities().find(own).map(crossfall::of).unwrap_or_default()
}

/// Works the corridor `handle` out again from its definition and the
/// crossfall rules kept beside it.
pub fn rebuild_at(document: &Document, handle: Handle) -> Result<Rebuilt, Error> {
    let data = civil(document, handle.value(), CivilKind::Corridor).ok_or_else(|| refuse("the object is not a corridor"))?;
    let definition = super::civil::corridor_read(data).0.ok_or_else(|| refuse("the corridor's definition cannot be read"))?;
    rebuild_defined(document, &definition, &crossfall::of_handle(document, handle.value()))
}

/// Works a corridor of the drawing out as `definition` and the crossfall
/// rules `rules` have it.
pub(super) fn rebuild_defined(document: &Document, definition: &c3d::CorridorDefinition, rules: &[Crossfall]) -> Result<Rebuilt, Error> {
    let mut out = Rebuilt::default();
    let mut ground = Ground::new(document);
    for (b, line) in definition.baselines.iter().enumerate() {
        let alignment = civil(document, line.alignment, CivilKind::Alignment)
            .ok_or_else(|| refuse("a baseline's alignment is not in the drawing"))?;
        let (along, gap_after) = path_and_gap(alignment)?;
        let (profile, exact) = profile(
            civil(document, line.profile, CivilKind::Profile)
                .ok_or_else(|| refuse("a baseline's profile is not in the drawing"))?,
        )?;
        if !exact {
            out.notes.push(Note::ProfileCurve(b));
        }
        let tilt = superelevation(alignment, &along);
        let mut regions = Vec::with_capacity(line.regions.len());
        for (r, region) in line.regions.iter().enumerate() {
            if gap_after && region.end > along.end() + 1e-6 {
                return Err(refuse(format!(
                    "a region runs past station {:.3}, where a part of the alignment that is not drawn begins",
                    along.end()
                )));
            }
            let mut assembly = assembly(document, region.assembly)?;
            for node in &mut assembly.nodes {
                let Some(part) = civil(document, node.key, CivilKind::Subassembly) else {
                    continue;
                };
                let targets: Vec<_> = region.targets.iter().filter(|t| t.subassembly == node.key).collect();
                let rule = rules.iter().find(|c| c.baseline == b && c.region == r && c.subassembly == node.key);
                let strings = rule.map(|c| c.lines);
                let (fit, target, slope) = fitting(part, &node.shape, &targets, tilt.as_deref(), strings, &mut ground);
                if let Some(lines) = strings {
                    if !fit.as_ref().is_some_and(|f| matches!(f, Fit::Strip { between: Some(_), .. })) {
                        out.notes.push(Note::CrossfallUnused(b, r, node.key));
                    }
                    for l in lines.into_iter().filter(|l| !ground.level_line(*l)) {
                        out.notes.push(Note::Crossfall(b, r, node.key, Some(l)));
                    }
                }
                node.fit = fit;
                if target {
                    out.notes.push(Note::Targets(b, r, node.key));
                }
                if slope {
                    out.notes.push(Note::Superelevation(b, r, node.key));
                }
            }
            let mut extra_stations: Vec<f64> = line.stations.iter().map(|s| s.0).collect();
            if region.frequency.at_superelevation_critical_points {
                match &tilt {
                    Some(t) => extra_stations.extend(t.iter().map(|t| t.0)),
                    None if !out.notes.contains(&Note::CriticalStations(b)) => {
                        out.notes.push(Note::CriticalStations(b));
                    }
                    None => {}
                }
            }
            let strings: Vec<u64> = rules.iter().filter(|c| c.baseline == b && c.region == r).flat_map(|c| c.lines).collect();
            extra_stations.extend(ground.stations(&along, region, &strings));
            regions.push(Region {
                start: region.start,
                end: region.end,
                frequency: frequency(&region.frequency),
                assembly,
                extra_stations,
            });
        }
        let baseline = Baseline {
            path: along,
            profile,
            regions,
        };
        let regions = baseline.build(&ground)?;
        for (r, (region, made)) in baseline.regions.iter().zip(&regions).enumerate() {
            let short = region.assembly.nodes.iter().filter(|n| n.fit.as_ref().is_some_and(|f| is_short(f, &baseline.path, made, &ground)));
            out.notes.extend(short.map(|n| Note::Short(b, r, n.key)));
            for n in &region.assembly.nodes {
                for gap in no_slope(n, &baseline.path, made, &ground) {
                    let note = match gap {
                        NoSlope::Missing(l) => Note::Crossfall(b, r, n.key, Some(l)),
                        NoSlope::Together => Note::Crossfall(b, r, n.key, None),
                    };
                    if !out.notes.contains(&note) {
                        out.notes.push(note);
                    }
                }
            }
        }
        out.baselines.push(RebuiltBaseline { baseline, regions });
    }
    Ok(out)
}

/// What a rebuilt corridor draws, in the drawing's coordinates.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Drawn {
    /// The links at each station with their codes, in the order the record
    /// of a built corridor lists them.
    pub links: Vec<(Vec<String>, Vec<[f64; 3]>)>,
    /// The feature lines with their code.
    pub lines: Vec<(String, Vec<[f64; 3]>)>,
    /// The areas of the subassemblies.
    pub shapes: Vec<Shapes>,
}

/// An area of a subassembly: its codes, and its outline at each station it
/// runs through.
pub type Shapes = (Vec<String>, Vec<Vec<[f64; 3]>>);

/// The areas of a corridor gathered station by station.
#[derive(Default)]
pub(super) struct ShapeRuns {
    places: rustc_hash::FxHashMap<(usize, usize, usize, usize), usize>,
    runs: Vec<Shapes>,
}

impl ShapeRuns {
    /// The outline at the next station of the area `of`: its baseline, its
    /// region, its subassembly and its own index there.
    pub(super) fn add(&mut self, of: (usize, usize, usize, usize), codes: &[String], outline: Vec<[f64; 3]>) {
        let at = *self.places.entry(of).or_insert(self.runs.len());
        if at == self.runs.len() {
            self.runs.push((codes.to_vec(), Vec::new()));
        }
        self.runs[at].1.push(outline);
    }

    pub(super) fn done(self) -> Vec<Shapes> {
        self.runs
    }
}

impl Rebuilt {
    /// Whether the rebuild lacks some of what the host application's has.
    pub fn loses(&self) -> bool {
        self.notes.iter().any(Note::loses)
    }

    pub fn drawn(&self) -> Drawn {
        let mut out = Drawn::default();
        let mut areas = ShapeRuns::default();
        for (b, line) in self.baselines.iter().enumerate() {
            let place = |s: f64, o: f64, e: f64| line.baseline.world(s, o, e);
            for (r, region) in line.regions.iter().enumerate() {
                for section in &region.sections {
                    for (part, shape) in section.subassemblies.iter().map(|m| &m.shape).enumerate() {
                        for (index, area) in shape.areas.iter().enumerate() {
                            let links = area.members.iter().filter_map(|l| shape.links.get(*l)).map(|l| l.members.as_slice());
                            let at = |i: usize| shape.points.get(i).and_then(|p| place(section.station, p.offset, p.elevation));
                            let outline = super::civil::outline(links).and_then(|ring| ring.into_iter().map(at).collect::<Option<Vec<_>>>());
                            if let Some(outline) = outline {
                                areas.add((b, r, part, index), &area.codes, outline);
                            }
                        }
                        for link in &shape.links {
                            let points: Option<Vec<[f64; 3]>> = link
                                .members
                                .iter()
                                .map(|i| {
                                    let p = shape.points.get(*i)?;
                                    place(section.station, p.offset, p.elevation)
                                })
                                .collect();
                            if let Some(points) = points.filter(|p| p.len() > 1) {
                                out.links.push((link.codes.clone(), points));
                            }
                        }
                    }
                }
                for l in region.feature_lines() {
                    let points: Vec<[f64; 3]> = l
                        .points
                        .iter()
                        .filter_map(|[s, o, e]| place(*s, *o, *e))
                        .collect();
                    if points.len() > 1 {
                        out.lines.push((l.code, points));
                    }
                }
            }
        }
        out.shapes = areas.done();
        out
    }

    pub fn section_count(&self) -> usize {
        let regions = self.baselines.iter().flat_map(|b| &b.regions);
        regions.map(|r| r.sections.len()).sum()
    }
}

/// What a corridor draws with its inputs in one state.
struct Kept {
    /// The corridor's handle, and the corridor as it was last found to match.
    corridor: u64,
    own: Weak<EntityType>,
    /// The objects it is made from, a fingerprint of their records, and
    /// each as it was last found to match: comparing the records of large
    /// surfaces at every drawing would take longer than drawing.
    from: Vec<u64>,
    print: u64,
    seen: Vec<Option<Seen>>,
    /// The rebuild; `None` when the sections the drawing holds are drawn.
    drawn: Option<Arc<Drawn>>,
    /// The surfaces of the rebuild.
    surfaces: Arc<Vec<Built>>,
    /// What [`rebuild_drawn`] said of the rebuild.
    said: Option<Outcome>,
    /// The corridor whose crossfall rules it was made with, and their
    /// [`crossfall::print`]: they are kept beside its record.
    rules: Option<(u64, u64)>,
}

impl Kept {
    /// Whether the corridor's inputs are as they were.
    fn holds(&mut self, document: &Document) -> bool {
        if self.rules.is_some_and(|(corridor, print)| crossfall::print(&crossfall::of_handle(document, corridor)) != print) {
            return false;
        }
        let now = seen(document, &self.from);
        let same = |(a, b): (&Option<Seen>, &Option<Seen>)| match (a, b) {
            (Some(a), Some(b)) => a.entity.ptr_eq(&b.entity) && a.beside == b.beside,
            (a, b) => a.is_none() && b.is_none(),
        };
        if self.seen.iter().zip(&now).all(same) {
            return true;
        }
        let holds = fingerprint(&|h| source(document, h), &self.from) == Some(self.print);
        if holds {
            self.seen = now;
        }
        holds
    }
}

/// The objects `from` as the drawing holds them. An edited one is another:
/// the reference to the old one keeps its place from being used again.
fn seen(document: &Document, from: &[u64]) -> Vec<Option<Seen>> {
    let one = |h: &u64| {
        let entity = document.get_entity_arc(Handle::new(*h))?;
        let beside = match &*entity {
            EntityType::Extended(x) => match &x.data {
                ExtendedEntityData::Civil(data) => super::civil::feature_line_record(data, document),
                _ => None,
            },
            _ => None,
        };
        let beside = beside.map(|bytes| {
            let mut hasher = rustc_hash::FxHasher::default();
            bytes.hash(&mut hasher);
            hasher.finish()
        });
        Some(Seen { entity: Arc::downgrade(&entity), beside })
    };
    from.iter().map(one).collect()
}

/// An object as it was seen: which it was, and a fingerprint of the record
/// that holds its points, for a feature line.
struct Seen {
    entity: Weak<EntityType>,
    beside: Option<u64>,
}

/// Corridors kept at once, and states of each; the least recently drawn
/// corridor and the oldest state go first.
const MOST_KEPT: usize = 64;

/// What the corridors draw, by their record's fingerprint and the
/// fingerprint of all they came from. An alignment, profile or assembly
/// edited since no longer matches, and undoing the edit matches again.
type Store = Mutex<lru::LruCache<u64, Vec<Kept>>>;

/// What the corridors of one drawing draw since they were rebuilt. The
/// drawing's session owns it, and it goes when the drawing is closed.
pub struct Rebuilds(Arc<Store>);

impl Default for Rebuilds {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(lru::LruCache::new(NonZeroUsize::new(MOST_KEPT).unwrap_or(NonZeroUsize::MIN)))))
    }
}

/// The rebuilds of the open drawings that have any. A corridor is drawn, cut
/// and saved from the document alone, which has no place for them:
/// [`rebuilds_of`] finds a document's by the objects it holds.
static OPEN: Mutex<Vec<Weak<Store>>> = Mutex::new(Vec::new());

impl Rebuilds {
    /// Lets [`rebuilds_of`] find these, and drops those of closed drawings.
    fn open(&self) {
        if let Ok(mut open) = OPEN.lock() {
            open.retain(|s| s.strong_count() > 0);
            if !open.iter().any(|s| std::ptr::eq(s.as_ptr(), Arc::as_ptr(&self.0))) {
                open.push(Arc::downgrade(&self.0));
            }
        }
    }

    /// Looks the rebuilds up again in `document`, the drawing of this
    /// session, after a change that names no object: every object a rebuild
    /// is known by can have been replaced by an equal one.
    pub fn follow(&self, document: &Document) {
        let Ok(mut kept) = self.0.lock() else { return };
        if kept.is_empty() || knows(&kept, document) {
            return;
        }
        for k in kept.iter_mut().flat_map(|(_, list)| list) {
            if k.holds(document) {
                k.own = own(document, k.corridor);
            }
        }
    }
}

fn own(document: &Document, corridor: u64) -> Weak<EntityType> {
    document.get_entity_arc(Handle::new(corridor)).map(|e| Arc::downgrade(&e)).unwrap_or_default()
}

/// Whether `document` holds an object the rebuilds were made from or for:
/// that very object, which copies of a document share and two drawings with
/// equal records do not.
fn knows(kept: &lru::LruCache<u64, Vec<Kept>>, document: &Document) -> bool {
    let holds = |h: u64, was: &Weak<EntityType>| document.get_entity_arc(Handle::new(h)).is_some_and(|e| std::ptr::eq(Arc::as_ptr(&e), was.as_ptr()));
    let by = |k: &Kept| holds(k.corridor, &k.own) || k.from.iter().zip(&k.seen).any(|(h, was)| was.as_ref().is_some_and(|w| holds(*h, &w.entity)));
    kept.iter().flat_map(|(_, list)| list).any(by)
}

/// The rebuilds of the drawing `document` is, or is a copy of (two sessions
/// can hold copies of one).
fn rebuilds_of(document: &Document) -> Vec<Arc<Store>> {
    let open: Vec<Arc<Store>> = OPEN.lock().map(|open| open.iter().filter_map(Weak::upgrade).collect()).unwrap_or_default();
    open.into_iter().filter(|s| s.lock().is_ok_and(|kept| knows(&kept, document))).collect()
}

/// An object of the drawing a corridor can be made from.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    pub entity: &'a EntityType,
    /// [`line_print`] of it.
    pub line: Option<u64>,
}

/// Finds an object of the drawing by its handle.
pub type Find<'a> = dyn Fn(u64) -> Option<Source<'a>> + 'a;

/// The object `handle` as the drawing holds it now.
pub fn source(document: &Document, handle: u64) -> Option<Source<'_>> {
    let entity = document.get_entity(Handle::new(handle))?;
    Some(Source { entity, line: line_print(document, entity) })
}

/// A fingerprint of `entity`'s points when it is a line a target can follow.
/// The points of a feature line are in its site's record, not in its own.
pub fn line_print(document: &Document, entity: &EntityType) -> Option<u64> {
    super::corridor_site::print(document, entity)
}

fn fingerprint(find: &Find, handles: &[u64]) -> Option<u64> {
    let mut hasher = rustc_hash::FxHasher::default();
    for h in handles {
        match find(*h) {
            // One since erased: undoing that is another state.
            None => u64::MAX.hash(&mut hasher),
            Some(Source { line: Some(print), .. }) => print.hash(&mut hasher),
            Some(Source { entity: EntityType::Extended(entity), .. }) => match &entity.data {
                ExtendedEntityData::Civil(data) => data.raw_dwg_data.as_ref()?.hash(&mut hasher),
                _ => return None,
            },
            Some(_) => return None,
        }
    }
    Some(hasher.finish())
}

fn record(data: &ToolsetEntity) -> Option<u64> {
    let mut hasher = rustc_hash::FxHasher::default();
    data.raw_dwg_data.as_ref()?.hash(&mut hasher);
    Some(hasher.finish())
}

/// The objects the corridor `data` is made from: its alignments, profiles,
/// assemblies with their subassemblies, targets, and the strings of its
/// crossfall rules `rules`.
pub fn inputs<'a>(find: &Find<'a>, data: &ToolsetEntity, rules: &[Crossfall]) -> Vec<u64> {
    let mut out: Vec<u64> = rules.iter().flat_map(|r| r.lines).collect();
    for b in super::civil::corridor_read(data).0.iter().flat_map(|d| &d.baselines) {
        out.extend([b.alignment, b.profile]);
        for region in &b.regions {
            out.push(region.assembly);
            out.extend(region.targets.iter().flat_map(|t| &t.objects));
            let layout = match find(region.assembly).map(|s| s.entity) {
                Some(EntityType::Extended(x)) => match &x.data {
                    ExtendedEntityData::Civil(a) if a.civil_kind() == Some(CivilKind::Assembly) => a.assembly_layout(),
                    _ => None,
                },
                _ => None,
            };
            out.extend(layout.into_iter().flat_map(|l| l.attachments).map(|a| a.subassembly));
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// What is kept of the corridor `data` with its inputs as they are now:
/// `Some(None)` when that is the drawing's own sections.
fn state(kept: &Store, document: &Document, data: &ToolsetEntity) -> Option<Option<Arc<Drawn>>> {
    if data.civil_kind() != Some(CivilKind::Corridor) {
        return None;
    }
    let mut kept = kept.lock().ok()?;
    if kept.is_empty() {
        return None;
    }
    let found = kept.get_mut(&record(data)?)?.iter_mut().find_map(|k| k.holds(document).then_some(k))?;
    found.own = own(document, found.corridor);
    Some(found.drawn.clone())
}

/// What the rebuild of the corridor `data` draws, when it was rebuilt with
/// its alignments, profiles and assemblies as they are now.
pub fn shown(document: &Document, data: &ToolsetEntity) -> Option<Arc<Drawn>> {
    if data.civil_kind() != Some(CivilKind::Corridor) {
        return None;
    }
    rebuilds_of(document).iter().find_map(|kept| state(kept, document, data).flatten())
}

/// Whether it is known what the corridor `data` draws with its inputs as
/// they are now: a rebuild, or the drawing's own sections.
pub fn is_settled(kept: &Rebuilds, document: &Document, data: &ToolsetEntity) -> bool {
    state(&kept.0, document, data).is_some()
}

/// Notes that the corridor `data`, of the handle `corridor` with the
/// crossfall rules `rules`, drew the drawing's own sections while its inputs
/// were as `find` gives them, unless what it drew then is known.
pub fn keep_stored(kept: &Rebuilds, find: &Find, data: &ToolsetEntity, corridor: u64, rules: &[Crossfall]) {
    let from = inputs(find, data, rules);
    let (Some(key), Some(print), Ok(mut kept)) = (record(data), fingerprint(find, &from), kept.0.lock()) else {
        return;
    };
    let list = kept.get_or_insert_mut(key, Vec::new);
    if !list.iter().any(|k| k.print == print) {
        // None is seen: the drawing may hold other objects by now.
        list.push(Kept { seen: from.iter().map(|_| Some(Seen { entity: Weak::new(), beside: None })).collect(), from, print, corridor: 0, own: Weak::new(), drawn: None, surfaces: Arc::default(), said: None, rules: Some((corridor, crossfall::print(rules))) });
    }
}

/// The surface `handle` as the last rebuild of its corridor makes it, with a
/// number that tells it from its other states. `None` when no corridor
/// rebuilt with its inputs as they are now makes it.
pub fn surface(document: &Document, handle: Handle) -> Option<(u64, Arc<TinSurface>)> {
    rebuilds_of(document).iter().find_map(|store| surface_in(store, document, handle))
}

fn surface_in(store: &Store, document: &Document, handle: Handle) -> Option<(u64, Arc<TinSurface>)> {
    let makes = |k: &Kept| k.surfaces.iter().any(|s| s.handle == handle.value());
    let corridors: Vec<u64> = {
        let kept = store.lock().ok()?;
        let mut found: Vec<u64> = kept.iter().flat_map(|(_, list)| list).filter(|k| makes(k)).map(|k| k.corridor).collect();
        found.sort_unstable();
        found.dedup();
        found
    };
    corridors.into_iter().find_map(|h| {
        let key = record(civil(document, h, CivilKind::Corridor)?)?;
        let (print, surfaces) = {
            let mut kept = store.lock().ok()?;
            let now = kept.get_mut(&key)?.iter_mut().filter(|k| makes(k)).find_map(|k| k.holds(document).then_some(k))?;
            (now.print, now.surfaces.clone())
        };
        let found = surfaces.iter().find(|s| s.handle == handle.value())?;
        // Triangulated when first asked for, with nothing locked.
        Some((print ^ key.rotate_left(32), found.tin()?))
    })
}

/// The surfaces rebuilt corridors make that the drawing has no object for
/// yet (the host application adds it when it builds the corridor), by name.
pub fn unplaced_surfaces(document: &Document) -> Vec<(String, Arc<TinSurface>)> {
    let stores = rebuilds_of(document);
    let corridors = document.entities().filter_map(|e| match e {
        EntityType::Extended(x) => match &x.data {
            ExtendedEntityData::Civil(data) if data.civil_kind() == Some(CivilKind::Corridor) => Some(data),
            _ => None,
        },
        _ => None,
    });
    let built = |data: &ToolsetEntity| -> Option<Arc<Vec<Built>>> {
        let key = record(data)?;
        stores.iter().find_map(|store| {
            let mut kept = store.lock().ok()?;
            kept.get_mut(&key)?.iter_mut().find_map(|k| k.holds(document).then(|| k.surfaces.clone()))
        })
    };
    let mut out = Vec::new();
    for surfaces in corridors.filter_map(built) {
        let loose = surfaces.iter().filter(|s| document.get_entity(Handle::new(s.handle)).is_none());
        out.extend(loose.filter_map(|s| Some((s.name.clone(), s.tin()?))));
    }
    out
}

/// The surfaces of the drawing the corridor `data` makes.
pub fn surfaces(data: &ToolsetEntity) -> Vec<Handle> {
    let definition = super::civil::corridor_read(data).0;
    definition.iter().flat_map(|d| &d.surfaces).filter(|s| s.surface != 0).map(|s| Handle::new(s.surface)).collect()
}

/// Whether the record of the corridor `data` holds built sections.
pub fn is_built(data: &ToolsetEntity) -> bool {
    super::civil::corridor_read(data).1
}

/// The name of the corridor `data`, when it has one.
pub fn name(data: &ToolsetEntity) -> Option<String> {
    super::civil::corridor_read(data).0.map(|d| d.name.clone()).filter(|n| !n.is_empty()).or_else(|| stored_name(data))
}

/// The name in the record of a civil object. Civil 3D writes a marker of
/// the class before it, and a list of files or a JSON text may follow.
pub fn stored_name(data: &ToolsetEntity) -> Option<String> {
    data.decode().strings.into_iter().find(|s| is_name(s))
}

pub(super) fn is_name(text: &str) -> bool {
    !text.is_empty() && !text.starts_with("AeccImp") && !text.starts_with(['[', '{'])
}

/// Whether the corridor `data` was rebuilt since its drawing was opened, with
/// whatever it was made from then.
pub fn was_rebuilt(kept: &Rebuilds, data: &ToolsetEntity) -> bool {
    let (Ok(kept), Some(key)) = (kept.0.lock(), record(data)) else {
        return false;
    };
    kept.peek(&key).is_some_and(|list| list.iter().any(|k| k.drawn.is_some()))
}

/// Whether two corridor records define the same corridor.
pub fn same_definition(a: &ToolsetEntity, b: &ToolsetEntity) -> bool {
    super::civil::corridor_read(a).0 == super::civil::corridor_read(b).0
}

/// What [`rebuild_drawn`] did.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// The corridor now draws `sections` rebuilt sections. The surfaces
    /// `left` are not worked out: they keep the triangles the drawing holds.
    Rebuilt { sections: usize, notes: Vec<Note>, left: Vec<String> },
    /// The drawing holds the sections the host application built, and a
    /// rebuild here would leave out what the notes say: those stay.
    KeptBuilt { notes: Vec<Note> },
    /// Lines it follows are gone, `gone`: it keeps the shape it was last
    /// built with, or the drawing's own sections, until they are replaced
    /// or taken out of it (see [`super::corridor_gone`]).
    KeptLast { gone: Vec<u64> },
}

/// What [`rebuild_drawn`] said of the corridor `handle` when it was rebuilt as
/// it is now; `None` when it was not.
pub fn rebuilt(rebuilds: &Rebuilds, document: &Document, handle: Handle) -> Option<Outcome> {
    let data = civil(document, handle.value(), CivilKind::Corridor)?;
    let mut kept = rebuilds.0.lock().ok()?;
    kept.get_mut(&record(data)?)?.iter_mut().find_map(|k| k.holds(document).then(|| k.said.clone()).flatten())
}

/// Rebuilds the corridor `handle` and keeps the result in `rebuilds`, those of
/// the drawing's session, for drawing it. The drawing's records do not change.
pub fn rebuild_drawn(rebuilds: &Rebuilds, document: &Document, handle: Handle) -> Result<Outcome, Error> {
    let data = civil(document, handle.value(), CivilKind::Corridor).ok_or_else(|| refuse("the object is not a corridor"))?;
    let rules = crossfall::of_handle(document, handle.value());
    let gone: Vec<u64> = super::corridor_gone::gone(document, handle).into_iter().map(|g| g.handle).collect();
    if !gone.is_empty() {
        return keep_last(rebuilds, document, data, handle, &rules, gone);
    }
    let built = rebuild_at(document, handle)?;
    if built.loses() && is_built(data) {
        return Ok(Outcome::KeptBuilt { notes: built.notes });
    }
    let sections = built.section_count();
    if sections == 0 {
        return Err(refuse("the corridor has no region to build"));
    }
    let find = |h: u64| source(document, h);
    let from = inputs(&find, data, &rules);
    let prints = record(data).zip(fingerprint(&find, &from));
    let (key, print) = prints.ok_or_else(|| refuse("the corridor's records cannot be read"))?;
    let drawn = Arc::new(built.drawn());
    let (surfaces, left) = built_surfaces(document, data, &built);
    rebuilds.open();
    let mut kept = rebuilds.0.lock().map_err(|_poisoned| refuse("the rebuilt corridors cannot be kept"))?;
    let list = kept.get_or_insert_mut(key, Vec::new);
    list.retain(|k| k.print != print);
    if list.len() >= MOST_KEPT {
        // The drawing's own sections cannot be worked out again.
        let oldest = list.iter().position(|k| k.drawn.is_some()).unwrap_or(0);
        list.remove(oldest);
    }
    let said = Outcome::Rebuilt { sections, notes: built.notes, left };
    list.push(Kept { seen: seen(document, &from), from, print, corridor: handle.value(), own: own(document, handle.value()), drawn: Some(drawn), surfaces: Arc::new(surfaces), said: Some(said.clone()), rules: Some((handle.value(), crossfall::print(&rules))) });
    Ok(said)
}

/// Keeps what the corridor `data` drew last, with lines it follows gone:
/// the last rebuild kept of it, else the drawing's own sections. Refused for
/// one that was never built.
fn keep_last(rebuilds: &Rebuilds, document: &Document, data: &ToolsetEntity, handle: Handle, rules: &[Crossfall], gone: Vec<u64>) -> Result<Outcome, Error> {
    let find = |h: u64| source(document, h);
    let from = inputs(&find, data, rules);
    let prints = record(data).zip(fingerprint(&find, &from));
    let (key, print) = prints.ok_or_else(|| refuse("the corridor's records cannot be read"))?;
    let said = Outcome::KeptLast { gone };
    rebuilds.open();
    let mut kept = rebuilds.0.lock().map_err(|_poisoned| refuse("the rebuilt corridors cannot be kept"))?;
    let list = kept.get_or_insert_mut(key, Vec::new);
    if let Some(k) = list.iter_mut().find(|k| k.print == print) {
        k.said = Some(said.clone());
        return Ok(said);
    }
    let last = list.iter().rev().find(|k| k.corridor == handle.value() && k.drawn.is_some());
    let (drawn, surfaces) = match last {
        Some(k) => (k.drawn.clone(), k.surfaces.clone()),
        None if is_built(data) => (None, Arc::default()),
        None => return Err(refuse("lines it follows are gone and it was never built")),
    };
    if list.len() >= MOST_KEPT {
        let oldest = list.iter().position(|k| k.drawn.is_some()).unwrap_or(0);
        list.remove(oldest);
    }
    list.push(Kept { seen: seen(document, &from), from, print, corridor: handle.value(), own: own(document, handle.value()), drawn, surfaces, said: Some(said.clone()), rules: Some((handle.value(), crossfall::print(rules))) });
    Ok(said)
}

/// The surfaces of the rebuild `built` of the corridor `data`, and the names
/// of those that are not followed.
fn built_surfaces(document: &Document, data: &ToolsetEntity, built: &Rebuilt) -> (Vec<Built>, Vec<String>) {
    let (mut out, mut left) = (Vec::new(), Vec::new());
    let Some(definition) = super::civil::corridor_read(data).0 else {
        return (out, left);
    };
    for s in definition.surfaces.iter().filter(|s| s.build) {
        // What the user did to the surface after the corridor made it.
        let steps = civil(document, s.surface, CivilKind::TinSurface).and_then(|t| t.tin_definitions()).map(|d| d.0).unwrap_or_default();
        let edits = steps.iter().filter(|d| !matches!(d.operation, c3d::TinOperation::CorridorSurface(_)));
        let Some(edits) = edits.map(super::corridor_surface::edit).collect::<Option<Vec<_>>>().filter(|_| !super::corridor_surface::unfollowed(s, &definition.boundaries)) else {
            left.push(s.name.clone());
            continue;
        };
        let regions = built.baselines.iter().flat_map(|b| b.regions.iter().map(|r| (&b.baseline, r.sections.as_slice())));
        let parts = super::corridor_surface::parts(regions, s, &definition, edits);
        out.push(Built::new(s.surface, s.name.clone(), parts));
    }
    (out, left)
}

#[cfg(test)]
#[path = "corridor_gap_tests.rs"]
mod gap_tests;
