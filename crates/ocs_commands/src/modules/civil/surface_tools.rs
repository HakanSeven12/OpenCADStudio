//! Surface analysis commands. A point picked on a surface names it (the
//! first surface under the point). SURFACESMOOTH and SURFACESIMPLIFY ask
//! their value and hand the surface back for the application to add the
//! result as a new surface; SURFACEWATERSHEDS, SURFACECATCHMENT,
//! SURFACEEXTRACT, SURFACESLOPEBANDS, SURFACEELEVATIONBANDS,
//! SURFACEASPECTS and SURFACESLOPEARROWS draw their
//! result as plain entities. SURFACEDRAPE takes an object and hands it
//! back for the application to drape on the surfaces. SURFACEADDPOINT,
//! SURFACEDELETEPOINT, SURFACESWAPEDGE and SURFACERAISE hand an edit back
//! for the application to record in the surface's definition.
//! SURFACEBOUNDEDVOLUME reports the cut and fill of a volume surface
//! inside a closed polyline.

use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdResult, CommitPreferences, InputKind};
use document::entities::{EntityCommon, Line, LwPolyline, LwVertex, Polyline3D};
use document::types::Color;
use document::{EntityType, Handle};
use glam::DVec3;

/// What a smooth or simplify answers: `_SURFACEDERIVE <S|P> <handle> <value>`.
pub const DERIVE: &str = "_SURFACEDERIVE";
/// What a drape answers: `_SURFACEDRAPE <handle>` (the object picked).
pub const DRAPE: &str = "_SURFACEDRAPE";
/// What an edit answers: `_SURFACEEDIT <handle> A x y z` (add a point),
/// `D x y` (delete the point there), `W x y` (swap the edge nearest) or
/// `R d` (raise by `d`).
pub const EDIT: &str = "_SURFACEEDIT";
/// What a bounded volume answers: `_SURFACEVOLUME x y <outline handle>`
/// (the point picked on the volume surface).
pub const VOLUME: &str = "_SURFACEVOLUME";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Smooth,
    Simplify,
    Watersheds,
    Catchment,
    Extract,
    SlopeBands,
    SlopeArrows,
    ElevationBands,
    Aspects,
    Drape,
    AddPoint,
    DeletePoint,
    SwapEdge,
    Raise,
    BoundedVolume,
}

const NAMES: [(&str, Kind); 15] = [
    ("SURFACESMOOTH", Kind::Smooth),
    ("SURFACESIMPLIFY", Kind::Simplify),
    ("SURFACEWATERSHEDS", Kind::Watersheds),
    ("SURFACECATCHMENT", Kind::Catchment),
    ("SURFACEEXTRACT", Kind::Extract),
    ("SURFACESLOPEBANDS", Kind::SlopeBands),
    ("SURFACESLOPEARROWS", Kind::SlopeArrows),
    ("SURFACEELEVATIONBANDS", Kind::ElevationBands),
    ("SURFACEASPECTS", Kind::Aspects),
    ("SURFACEDRAPE", Kind::Drape),
    ("SURFACEADDPOINT", Kind::AddPoint),
    ("SURFACEDELETEPOINT", Kind::DeletePoint),
    ("SURFACESWAPEDGE", Kind::SwapEdge),
    ("SURFACERAISE", Kind::Raise),
    ("SURFACEBOUNDEDVOLUME", Kind::BoundedVolume),
];

/// The slope band breaks Enter takes, in percent.
const SLOPE_BREAKS: &str = "2,5,10,20,50";

impl Kind {
    pub fn of(command: &str) -> Option<Kind> {
        NAMES.iter().find(|(n, _)| *n == command).map(|(_, k)| *k)
    }

    /// Whether the command asks a value after the surface.
    fn asks_value(self) -> bool {
        !matches!(self, Kind::Watersheds | Kind::Catchment | Kind::Drape | Kind::DeletePoint | Kind::SwapEdge | Kind::BoundedVolume)
    }

    /// The value Enter takes.
    fn default_value(self) -> &'static str {
        match self {
            Kind::Smooth => "3",
            Kind::Simplify => "0.1",
            Kind::SlopeBands => SLOPE_BREAKS,
            // The surface's own elevation there.
            Kind::AddPoint => "",
            Kind::ElevationBands => "5",
            Kind::Aspects => "8",
            _ => "1",
        }
    }
}

/// What SURFACEEXTRACT takes from a surface's style: its `(minor, major)`
/// contour intervals and what its border, major and minor contours carry.
#[derive(Default)]
struct ExtractStyle {
    intervals: Option<(f64, f64)>,
    border: Option<EntityCommon>,
    major: Option<EntityCommon>,
    minor: Option<EntityCommon>,
}

pub struct SurfaceToolCommand {
    kind: Kind,
    surfaces: Vec<(Handle, ocs_tin::Tin)>,
    /// SURFACEEXTRACT: each surface's style, in `surfaces` order.
    extract: Vec<ExtractStyle>,
    /// SURFACEBOUNDEDVOLUME: the surfaces that hold a volume.
    volumes: Vec<Handle>,
    picked: Option<usize>,
    /// Where the surface was picked (SURFACEADDPOINT adds the point there).
    at: DVec3,
}

fn polyline(points: Vec<ocs_tin::Vector3>, closed: bool, color: Option<Color>) -> Option<EntityType> {
    let mut points: Vec<_> = points.into_iter().map(crate::entities::civil::drawing_point).collect();
    if closed && points.len() > 2 && points.first() == points.last() {
        points.pop();
    }
    if points.len() < if closed { 3 } else { 2 } {
        return None;
    }
    let mut p = Polyline3D::from_points(points);
    if closed {
        p.close();
    }
    if let Some(c) = color {
        p.common.color = c;
    }
    Some(EntityType::Polyline3D(Box::new(p)))
}

/// A contour run as a polyline at its elevation, as Civil 3D extracts
/// contours.
fn contour(run: Vec<ocs_tin::Vector3>) -> Option<EntityType> {
    let mut points: Vec<_> = run.into_iter().map(crate::entities::civil::drawing_point).collect();
    let closed = points.len() > 3 && points.first() == points.last();
    if closed {
        points.pop();
    }
    if points.len() < 2 {
        return None;
    }
    let mut p = LwPolyline::new();
    p.elevation = points[0].z;
    p.vertices = points.iter().map(|q| LwVertex::new(document::types::Vector2::new(q.x, q.y))).collect();
    p.is_closed = closed;
    Some(EntityType::LwPolyline(p))
}

/// `entity` carrying `common` when there is one.
fn carrying(mut entity: EntityType, common: Option<&EntityCommon>) -> EntityType {
    if let Some(common) = common {
        *entity.common_mut() = common.clone();
    }
    entity
}

/// The object `handle` draped on the first surface it crosses: one 3D
/// polyline per stretch over the surface. `None` when the object has no
/// line to drape.
pub fn drape(document: &document::Document, handle: Handle) -> Option<Vec<EntityType>> {
    let path = super::quick_profile::object_path(document, document.get_entity(handle)?)?;
    let line: Vec<ocs_tin::Vector2> = path.iter().map(|p| ocs_tin::Vector2::new(p[0], p[1])).collect();
    let runs = super::quick_profile::surfaces(document)
        .into_iter()
        .map(|(_, _, tin)| crate::entities::civil::engine_tin_of(&tin).drape(&line).unwrap_or_default())
        .find(|runs| runs.iter().any(|r| r.len() >= 2))
        .unwrap_or_default();
    Some(runs.into_iter().filter_map(|run| polyline(run, false, None)).collect())
}

/// The sources and the cut and fill factors of the volume surface `e`;
/// `None` for anything else.
fn volume_definition(e: &EntityType) -> Option<(Vec<u64>, (f64, f64))> {
    use document::classes::aec::civil::TinOperation;
    let EntityType::Extended(x) = e else { return None };
    let document::entities::ExtendedEntityData::Civil(a) = &x.data else { return None };
    a.tin_definitions()?.0.into_iter().find_map(|d| match d.operation {
        TinOperation::TinVolume { cut_factor, fill_factor } | TinOperation::GridVolume { cut_factor, fill_factor, .. } => Some((d.sources, (cut_factor, fill_factor))),
        _ => None,
    })
}

/// The cut, fill and net volume of the volume surface under `at` inside
/// the closed polyline `outline`, its cut and fill factors applied, as the
/// line the command reports; `Err` the reason when there is none.
pub fn bounded_volume_report(document: &document::Document, at: [f64; 2], outline: Handle) -> Result<String, String> {
    let no_volume = || crate::tr!("surface-tools", "no-volume-surface");
    let no_outline = || crate::tr!("surface-tools", "no-outline");
    let mut volumes = document.model_space_entities().filter_map(|e| volume_definition(e).map(|(sources, factors)| (e.common().handle, sources, factors)));
    let (_, sources, (cut_factor, fill_factor)) = volumes
        .find(|(h, _, _)| crate::entities::civil::engine_tin(document, *h).is_some_and(|t| t.elevations().at(at[0], at[1]).is_some()))
        .ok_or_else(no_volume)?;
    // The comparison surface first, then the base (the definition's order).
    let drawn = |h: Option<&u64>| h.and_then(|h| crate::entities::civil::engine_tin(document, Handle::new(*h))).map(|t| t.drawn_triangles()).ok_or_else(no_volume);
    let (comparison, base) = (drawn(sources.first())?, drawn(sources.get(1))?);
    let mut path = document.get_entity(outline).and_then(|e| super::quick_profile::object_path(document, e)).ok_or_else(no_outline)?;
    // A closed object ends where it starts; an open one bounds nothing.
    let closed = path.len() > 3 && path.first().zip(path.last()).is_some_and(|(a, b)| (0..2).all(|k| (a[k] - b[k]).abs() <= 1e-9 * a[k].abs().max(1.0)));
    if !closed {
        return Err(no_outline());
    }
    path.pop();
    let outline: Vec<ocs_tin::Vector3> = path.iter().map(|p| ocs_tin::Vector3::new(p[0], p[1], 0.0)).collect();
    let r = ocs_tin::volume::bounded_volume(&base, &comparison, crate::entities::civil::metres_per_unit(document), &outline).map_err(|e| e.0)?;
    let (cut, fill) = (r.cut * cut_factor, r.fill * fill_factor);
    Ok(crate::tr!("surface-tools", "volume-report", cut = format!("{cut:.3}"), fill = format!("{fill:.3}"), net = format!("{:.3}", fill - cut), area = format!("{:.3}", r.area)))
}

impl SurfaceToolCommand {
    pub fn new(kind: Kind, document: &document::Document) -> Self {
        use crate::entities::civil::{surface_component_common, surface_intervals, SURFACE_BOUNDARY, SURFACE_MAJOR_CONTOUR, SURFACE_MINOR_CONTOUR};
        let surfaces: Vec<_> = super::quick_profile::surfaces(document).into_iter().map(|(h, _, tin)| (h, crate::entities::civil::engine_tin_of(&tin))).collect();
        let extract = match kind {
            Kind::Extract => surfaces
                .iter()
                .map(|(h, _)| ExtractStyle {
                    intervals: surface_intervals(document, *h),
                    border: surface_component_common(document, *h, SURFACE_BOUNDARY),
                    major: surface_component_common(document, *h, SURFACE_MAJOR_CONTOUR),
                    minor: surface_component_common(document, *h, SURFACE_MINOR_CONTOUR),
                })
                .collect(),
            _ => Vec::new(),
        };
        let volumes = match kind {
            Kind::BoundedVolume => document.model_space_entities().filter(|e| volume_definition(e).is_some()).map(|e| e.common().handle).collect(),
            _ => Vec::new(),
        };
        SurfaceToolCommand { kind, surfaces, extract, volumes, picked: None, at: DVec3::ZERO }
    }

    /// The edit a pick at `pt` on surface `k` answers, for the edits that
    /// need no value; `None` when nothing is near.
    fn edit_at(&self, k: usize, pt: DVec3) -> Option<String> {
        let (handle, tin) = &self.surfaces[k];
        let h = handle.value();
        match self.kind {
            Kind::DeletePoint => {
                // The drawn vertex nearest the pick (the definition names
                // a vertex by its exact plan position).
                let used: std::collections::HashSet<usize> = tin.triangles.iter().zip(&tin.drawn).filter(|(_, d)| **d).flat_map(|(t, _)| *t).collect();
                let v = used.into_iter().map(|i| crate::entities::civil::drawing_point(tin.vertices[i])).min_by(|a, b| (a.x - pt.x).hypot(a.y - pt.y).total_cmp(&(b.x - pt.x).hypot(b.y - pt.y)))?;
                Some(format!("{EDIT} {h:X} D {} {}", v.x, v.y))
            }
            _ => Some(format!("{EDIT} {h:X} W {} {}", pt.x, pt.y)),
        }
    }

    /// The contour interval Enter takes: the picked surface's minor
    /// interval, 1 without a style.
    fn extract_default(&self) -> String {
        self.picked.and_then(|k| self.extract.get(k)?.intervals).map_or_else(|| "1".to_string(), |(minor, _)| minor.to_string())
    }

    /// `false` when the drawing has no surface to work on.
    pub fn has_surfaces(&self) -> bool {
        !self.surfaces.is_empty()
    }

    fn outlines(tin: &ocs_tin::Tin, members: &[usize], color: Option<Color>) -> Vec<EntityType> {
        tin.outline_of(members).into_iter().filter_map(|ring| polyline(ring, true, color)).collect()
    }

    /// What a command that needs no value draws for surface `k` picked at
    /// `pt`.
    fn draw_at_once(&self, k: usize, pt: DVec3) -> Vec<EntityType> {
        let tin = &self.surfaces[k].1;
        match self.kind {
            Kind::Watersheds => tin.watersheds().iter().flat_map(|w| Self::outlines(tin, &w.triangles, None)).collect(),
            _ => tin.catchment(ocs_tin::Vector2::new(pt.x, pt.y)).map(|w| Self::outlines(tin, &w.triangles, None)).unwrap_or_default(),
        }
    }

    /// What the command draws for the value `text`; `None` for a value it
    /// does not take.
    fn draw_with(&self, k: usize, text: &str) -> Option<Vec<EntityType>> {
        let tin = &self.surfaces[k].1;
        // Each band in its own colour index, from 1 (red) up.
        let banded = |bands: Vec<Vec<usize>>| bands.iter().enumerate().flat_map(|(b, members)| Self::outlines(tin, members, Some(Color::Index((b % 255 + 1) as u8)))).collect::<Vec<_>>();
        if self.kind == Kind::SlopeBands {
            let mut breaks = vec![0.0];
            for part in text.split(',') {
                let v = part.trim().parse::<f64>().ok().map(|v| v / 100.0).filter(|v| v.is_finite() && *v > *breaks.last().unwrap_or(&0.0))?;
                breaks.push(v);
            }
            breaks.push(f64::INFINITY);
            return Some(banded(tin.slope_bands(&breaks)));
        }
        let value = text.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0)?;
        Some(match self.kind {
            Kind::ElevationBands | Kind::Aspects if value.fract() != 0.0 || value > 255.0 => return None,
            Kind::ElevationBands => {
                let z = tin.drawn_triangles().iter().flat_map(|t| t.map(|p| p.z)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)));
                let n = value as usize;
                let mut breaks: Vec<f64> = (0..=n).map(|k| z.0 + (z.1 - z.0) * k as f64 / n as f64).collect();
                // The top break takes the highest triangle in.
                breaks[n] = f64::INFINITY;
                banded(tin.mean_elevation_bands(&breaks))
            }
            Kind::Aspects => banded(tin.aspect_bands(value as usize)),
            // The border and the contours on the layers and in the
            // colours the style gives them, contours at their elevation.
            Kind::Extract => {
                let style = self.extract.get(k);
                let major = style.and_then(|s| s.intervals).map(|(_, major)| major);
                let mut out: Vec<EntityType> = tin.boundary().into_iter().filter_map(|ring| polyline(ring, true, None)).map(|e| carrying(e, style.and_then(|s| s.border.as_ref()))).collect();
                out.extend(tin.contours(value).into_iter().filter_map(|(z, run)| {
                    let is_major = major.is_some_and(|major| crate::entities::civil::is_major_contour(z, major));
                    let common = style.and_then(|s| if is_major { s.major.as_ref() } else { s.minor.as_ref() });
                    contour(run).map(|e| carrying(e, common))
                }));
                out
            }
            _ => tin
                .slope_arrows(value)
                .into_iter()
                .map(|(a, b)| EntityType::Line(Line::from_points(crate::entities::civil::drawing_point(a), crate::entities::civil::drawing_point(b))))
                .collect(),
        })
    }

    fn take(&mut self, text: &str) -> CmdResult {
        let Some(k) = self.picked else { return CmdResult::NeedPoint };
        // An elevation and a height may be zero or below.
        let bad = || {
            CmdResult::ReportError(match self.kind {
                Kind::AddPoint | Kind::Raise => crate::t!("Requires a number.").into_owned(),
                _ => crate::tr!("surface-tools", "bad-value"),
            })
        };
        match self.kind {
            Kind::AddPoint | Kind::Raise => {
                let text = text.trim();
                let value = if text.is_empty() && self.kind == Kind::AddPoint {
                    self.surfaces[k].1.elevations().at(self.at.x, self.at.y)
                } else {
                    text.parse::<f64>().ok().filter(|v| v.is_finite())
                };
                let Some(value) = value else { return bad() };
                let h = self.surfaces[k].0.value();
                CmdResult::Dispatch(match self.kind {
                    Kind::AddPoint => format!("{EDIT} {h:X} A {} {} {value}", self.at.x, self.at.y),
                    _ => format!("{EDIT} {h:X} R {value}"),
                })
            }
            Kind::Smooth | Kind::Simplify => {
                let Some(value) = text.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0) else { return bad() };
                let (letter, value) = match self.kind {
                    Kind::Smooth => ("S", value.round().clamp(1.0, 100.0)),
                    _ => ("P", value),
                };
                CmdResult::Dispatch(format!("{DERIVE} {letter} {:X} {value}", self.surfaces[k].0.value()))
            }
            _ => match self.draw_with(k, text) {
                None => bad(),
                Some(drawn) if drawn.is_empty() => CmdResult::ReportError(crate::tr!("surface-tools", "nothing")),
                Some(drawn) => CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(drawn)),
            },
        }
    }
}

/// Bands keep the colour of their band and extracted objects the layer
/// and colour of their style component; everything else takes the
/// current style.
impl CommitPreferences for SurfaceToolCommand {
    fn preserve_commit_appearance(&self) -> bool {
        matches!(self.kind, Kind::SlopeBands | Kind::ElevationBands | Kind::Aspects | Kind::Extract)
    }

    fn preserve_commit_layer(&self) -> bool {
        self.kind == Kind::Extract
    }
}

impl CadCommand for SurfaceToolCommand {
    fn commit_preferences(&self) -> Option<&dyn CommitPreferences> {
        Some(self)
    }

    fn name(&self) -> &'static str {
        NAMES.iter().find(|(_, k)| *k == self.kind).map_or("SURFACESMOOTH", |(n, _)| *n)
    }

    fn prompt(&self) -> String {
        match (self.picked, self.kind) {
            (None, Kind::Drape) => crate::tr!("surface-tools", "pick-object"),
            (None, Kind::Catchment) => crate::tr!("surface-tools", "pick-catchment"),
            (None, Kind::BoundedVolume) => crate::tr!("surface-tools", "pick-volume"),
            (Some(_), Kind::BoundedVolume) => crate::tr!("surface-tools", "pick-outline"),
            (None, _) => crate::tr!("surface-tools", "pick"),
            (Some(_), Kind::Smooth) => crate::tr!("surface-tools", "passes"),
            (Some(_), Kind::Simplify) => crate::tr!("surface-tools", "tolerance"),
            (Some(_), Kind::Extract) => crate::tr!("surface-tools", "interval", value = self.extract_default()),
            (Some(_), Kind::SlopeBands) => crate::tr!("surface-tools", "breaks"),
            (Some(_), Kind::ElevationBands) => crate::tr!("surface-tools", "band-count"),
            (Some(_), Kind::Aspects) => crate::tr!("surface-tools", "sector-count"),
            (Some(_), Kind::AddPoint) => crate::tr!("surface-tools", "point-elevation"),
            (Some(_), Kind::Raise) => crate::tr!("surface-tools", "raise-by"),
            (Some(_), _) => crate::tr!("surface-tools", "arrow-length"),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.picked {
            None => InputKind::Point,
            Some(_) => InputKind::SingleToken,
        }
    }

    fn needs_entity_pick(&self) -> bool {
        self.kind == Kind::Drape || (self.kind == Kind::BoundedVolume && self.picked.is_some())
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        if handle == Handle::NULL {
            return CmdResult::ReportError(self.prompt());
        }
        match self.kind {
            Kind::BoundedVolume => CmdResult::Dispatch(format!("{VOLUME} {} {} {:X}", self.at.x, self.at.y, handle.value())),
            _ => CmdResult::Dispatch(format!("{DRAPE} {:X}", handle.value())),
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.picked.is_some() || self.kind == Kind::Drape {
            return CmdResult::NeedPoint;
        }
        // The volume surface lies over the surfaces it compares.
        let volume = self.kind == Kind::BoundedVolume;
        let Some(k) = self.surfaces.iter().position(|(h, s)| (!volume || self.volumes.contains(h)) && s.elevations().at(pt.x, pt.y).is_some()) else {
            return CmdResult::ReportError(if volume { crate::tr!("surface-tools", "no-volume-surface") } else { crate::tr!("surface-tools", "off-surface") });
        };
        if self.kind.asks_value() {
            self.picked = Some(k);
            self.at = pt;
            return CmdResult::NeedPoint;
        }
        if self.kind == Kind::BoundedVolume {
            self.picked = Some(k);
            self.at = pt;
            return CmdResult::NeedPoint;
        }
        if matches!(self.kind, Kind::DeletePoint | Kind::SwapEdge) {
            return self.edit_at(k, pt).map_or(CmdResult::ReportError(crate::tr!("surface-tools", "nothing")), CmdResult::Dispatch);
        }
        match self.draw_at_once(k, pt) {
            drawn if drawn.is_empty() => CmdResult::ReportError(crate::tr!("surface-tools", "nothing")),
            drawn => CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(drawn)),
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        self.picked?;
        // The outline is an object, not a value.
        (self.kind != Kind::BoundedVolume).then(|| self.take(text))
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.picked {
            Some(_) if self.kind == Kind::BoundedVolume => CmdResult::Cancel,
            Some(_) if self.kind == Kind::Extract => self.take(&self.extract_default()),
            Some(_) => self.take(self.kind.default_value()),
            None => CmdResult::Cancel,
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["SURFACESMOOTH", "SURFACESIMPLIFY", "SURFACEWATERSHEDS", "SURFACECATCHMENT", "SURFACEEXTRACT", "SURFACESLOPEBANDS", "SURFACESLOPEARROWS", "SURFACEELEVATIONBANDS", "SURFACEASPECTS", "SURFACEDRAPE", "SURFACEADDPOINT", "SURFACEDELETEPOINT", "SURFACESWAPEDGE", "SURFACERAISE", "SURFACEBOUNDEDVOLUME"]
});

#[cfg(test)]
mod tests {
    use super::*;

    fn bowls() -> ocs_tin::Tin {
        let n = 8;
        let mut tin = ocs_tin::Tin::default();
        for i in 0..=n {
            for j in 0..=n {
                let (x, y) = (i as f64, j as f64);
                tin.vertices.push(ocs_tin::Vector3::new(x, y, ((x - 2.0).powi(2) + (y - 4.0).powi(2)).min((x - 6.0).powi(2) + (y - 4.0).powi(2))));
            }
        }
        let id = |i: usize, j: usize| i * (n + 1) + j;
        for i in 0..n {
            for j in 0..n {
                tin.triangles.push([id(i, j), id(i + 1, j), id(i + 1, j + 1)]);
                tin.triangles.push([id(i, j), id(i + 1, j + 1), id(i, j + 1)]);
            }
        }
        tin.drawn = vec![true; tin.triangles.len()];
        tin
    }

    fn command(kind: Kind) -> SurfaceToolCommand {
        SurfaceToolCommand { kind, surfaces: vec![(Handle::new(0x2A), bowls())], extract: Vec::new(), volumes: vec![Handle::new(0x2A)], picked: None, at: DVec3::ZERO }
    }

    fn drawn(r: CmdResult) -> Vec<EntityType> {
        let CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(e)) = r else { panic!("entities") };
        e
    }

    #[test]
    fn watersheds_and_a_catchment_are_drawn_as_closed_outlines() {
        let all = drawn(command(Kind::Watersheds).on_point(DVec3::new(3.0, 3.0, 0.0)));
        assert!(all.len() >= 2, "{}", all.len());
        assert!(all.iter().all(|e| matches!(e, EntityType::Polyline3D(p) if p.is_closed())));
        let one = drawn(command(Kind::Catchment).on_point(DVec3::new(1.2, 3.3, 0.0)));
        assert!(!one.is_empty() && one.len() < all.len());
    }

    #[test]
    fn values_are_asked_and_enter_takes_the_default() {
        let mut c = command(Kind::Smooth);
        assert!(matches!(c.on_point(DVec3::new(30.0, 3.0, 0.0)), CmdResult::ReportError(_)));
        assert!(matches!(c.on_point(DVec3::new(3.0, 3.0, 0.0)), CmdResult::NeedPoint));
        assert!(matches!(c.on_text_input("x"), Some(CmdResult::ReportError(_))));
        let Some(CmdResult::Dispatch(line)) = c.on_text_input("4") else { panic!("a dispatch") };
        assert_eq!(line, format!("{DERIVE} S 2A 4"));
        let mut c = command(Kind::Extract);
        c.on_point(DVec3::new(3.0, 3.0, 0.0));
        let e = drawn(c.on_enter());
        assert!(e.iter().filter(|e| matches!(e, EntityType::Polyline3D(p) if p.is_closed())).count() == 1 && e.len() > 5);
        assert!(e.iter().skip(1).all(|e| matches!(e, EntityType::LwPolyline(p) if p.elevation.fract() == 0.0)));
        // With a style: Enter takes its minor interval, majors and minors
        // carry their component's layer.
        let layer = |name: &str| EntityCommon { layer: name.into(), ..Default::default() };
        let mut c = command(Kind::Extract);
        c.extract = vec![ExtractStyle { intervals: Some((2.0, 4.0)), border: Some(layer("B")), major: Some(layer("MAJ")), minor: Some(layer("MIN")) }];
        c.on_point(DVec3::new(3.0, 3.0, 0.0));
        let e = drawn(c.on_enter());
        assert_eq!(e[0].common().layer, "B");
        for e in &e[1..] {
            let EntityType::LwPolyline(p) = e else { panic!("a contour") };
            assert_eq!(p.elevation % 2.0, 0.0);
            assert_eq!(e.common().layer, if p.elevation % 4.0 == 0.0 { "MAJ" } else { "MIN" });
        }
        let mut c = command(Kind::SlopeBands);
        c.on_point(DVec3::new(3.0, 3.0, 0.0));
        assert!(matches!(c.on_text_input("5,2"), Some(CmdResult::ReportError(_))));
        let e = drawn(c.on_enter());
        assert!(e.iter().all(|e| matches!(e.common().color, Color::Index(1..=6))));
        for kind in [Kind::ElevationBands, Kind::Aspects] {
            let mut c = command(kind);
            c.on_point(DVec3::new(3.0, 3.0, 0.0));
            assert!(matches!(c.on_text_input("2.5"), Some(CmdResult::ReportError(_))));
            let e = drawn(c.on_enter());
            assert!(!e.is_empty() && e.iter().all(|e| matches!(e.common().color, Color::Index(1..=8))));
            assert!(c.preserve_commit_appearance());
        }
        let mut c = command(Kind::SlopeArrows);
        c.on_point(DVec3::new(3.0, 3.0, 0.0));
        assert!(drawn(c.on_text_input("0.5").unwrap()).iter().all(|e| matches!(e, EntityType::Line(_))));
    }

    #[test]
    fn edits_hand_back_what_to_record() {
        let dispatch = |r: CmdResult| match r {
            CmdResult::Dispatch(line) => line,
            _ => panic!("a dispatch"),
        };
        let mut c = command(Kind::AddPoint);
        c.on_point(DVec3::new(2.0, 4.0, 0.0));
        // Enter takes the surface's elevation there (a bowl's bottom).
        assert_eq!(dispatch(c.on_enter()), format!("{EDIT} 2A A 2 4 0"));
        let mut c = command(Kind::Raise);
        c.on_point(DVec3::new(3.0, 3.0, 0.0));
        assert_eq!(dispatch(c.on_text_input("-1.5").unwrap()), format!("{EDIT} 2A R -1.5"));
        assert_eq!(dispatch(command(Kind::DeletePoint).on_point(DVec3::new(3.2, 2.9, 0.0))), format!("{EDIT} 2A D 3 3"));
        assert_eq!(dispatch(command(Kind::SwapEdge).on_point(DVec3::new(3.5, 3.5, 0.0))), format!("{EDIT} 2A W 3.5 3.5"));
    }

    /// A base plane at 100 and a comparison whose depth over it is
    /// (x - 50) / 10: inside the rectangle x 20..70, y 20..60 the cut is
    /// 30 x 40 x 1.5 = 1,800 and the fill 20 x 40 x 1 = 800.
    #[test]
    fn a_bounded_volume_is_reported_inside_the_outline() {
        use document::classes::aec::civil::{add_tin_surface_from_triangles, add_tin_volume_surface, SurfaceProperties};
        use document::types::Vector3;
        crate::entities::civil::use_surface_engine();
        let mut doc = document::Document::new();
        let base = [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)].map(|(x, y)| Vector3::new(x, y, 100.0));
        let base = add_tin_surface_from_triangles(&mut doc, "B", &base, &[[0, 1, 2], [0, 2, 3]], &[false; 2], None).unwrap();
        let comparison = [(-20.0, -20.0), (80.0, -20.0), (80.0, 120.0), (-20.0, 120.0), (30.0, 37.0)].map(|(x, y)| Vector3::new(x, y, 100.0 + (x - 50.0) / 10.0));
        let comparison = add_tin_surface_from_triangles(&mut doc, "C", &comparison, &[[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]], &[false; 4], None).unwrap();
        let props = SurfaceProperties { name: "V".into(), description: String::new(), ..SurfaceProperties::default() };
        add_tin_volume_surface(&mut doc, &props, base, comparison, (1.0, 1.0)).unwrap();
        let mut line = document::entities::LwPolyline::new();
        line.is_closed = true;
        for (x, y) in [(20.0, 20.0), (20.0, 60.0), (70.0, 60.0), (70.0, 20.0)] {
            line.vertices.push(document::entities::LwVertex::from_coords(x, y));
        }
        let outline = doc.add_entity(EntityType::LwPolyline(line)).unwrap();
        let report = bounded_volume_report(&doc, [40.0, 40.0], outline).unwrap();
        assert!(report.contains("1800.000") && report.contains("800.000") && report.contains("-1000.000") && report.contains("2000.000"), "{report}");
        assert!(bounded_volume_report(&doc, [500.0, 500.0], outline).is_err());
        // The same corners left open bound nothing.
        let Some(EntityType::LwPolyline(line)) = doc.get_entity_mut(outline) else { panic!("the outline") };
        line.is_closed = false;
        assert_eq!(bounded_volume_report(&doc, [40.0, 40.0], outline), Err(crate::tr!("surface-tools", "no-outline")));
        // The pick finds the volume surface over the surfaces it compares,
        // and refuses a spot that only one of those covers.
        let mut c = SurfaceToolCommand::new(Kind::BoundedVolume, &doc);
        assert!(c.surfaces.len() == 3 && c.volumes.len() == 1);
        assert!(matches!(c.on_point(DVec3::new(-10.0, 50.0, 0.0)), CmdResult::ReportError(_)));
        assert!(matches!(c.on_point(DVec3::new(40.0, 40.0, 0.0)), CmdResult::NeedPoint));
        assert_eq!(c.picked.map(|k| c.surfaces[k].0), Some(c.volumes[0]));
    }

    /// Enter or a number at the outline prompt draws nothing.
    #[test]
    fn a_bounded_volume_without_an_outline_draws_nothing() {
        let mut c = command(Kind::BoundedVolume);
        assert!(matches!(c.on_point(DVec3::new(3.0, 3.0, 0.0)), CmdResult::NeedPoint));
        assert!(c.needs_entity_pick());
        assert!(c.on_text_input("5").is_none());
        assert!(matches!(c.on_enter(), CmdResult::Cancel));
    }

    /// A surface can be lowered, so a wrong height does not ask for a
    /// positive one.
    #[test]
    fn a_wrong_height_asks_for_a_number() {
        for (kind, message) in [(Kind::Raise, "Requires a number."), (Kind::AddPoint, "Requires a number."), (Kind::Smooth, "Enter a positive number.")] {
            let mut c = command(kind);
            c.on_point(DVec3::new(3.0, 3.0, 0.0));
            let Some(CmdResult::ReportError(error)) = c.on_text_input("x") else { panic!("an error") };
            assert_eq!(error, message);
        }
    }

    #[test]
    fn a_drape_hands_back_the_object() {
        let mut c = command(Kind::Drape);
        assert!(c.needs_entity_pick());
        let CmdResult::Dispatch(line) = c.on_entity_pick(Handle::new(0x1F), DVec3::ZERO) else { panic!("a dispatch") };
        assert_eq!(line, format!("{DRAPE} 1F"));
    }
}
