//! The point creation commands that place COGO points along an alignment:
//! at a station and offset, at equal divisions, at a station interval, at
//! the alignment's geometry points, radial or perpendicular to it, from a
//! station/offset file, and at a profile's geometry points. Divide, Measure,
//! At Geometry Points, Radial or Perpendicular and Profile Geometry Points
//! ask for a profile of the alignment when it has a profile view: a point
//! within the profile's stations takes its elevation from it.

use super::typed::{length, whole};
use crate::command::{CadCommand, CmdOption, CmdResult, InputKind, PointPickContext};
use crate::entities::curve::entity_curve;
use document::entities::{ExtendedEntityData, LwPolyline, LwVertex};
use document::types::Vector2;
use document::{EntityType, Handle};
use glam::{DVec2, DVec3};
use ocs_geom::geom2d::Curve;
use ocs_geom::space::PlanarCurve;
use std::collections::VecDeque;
use crate::command::result::DocumentEdit;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    StationOffset,
    Divide,
    Measure,
    GeometryPoints,
    Radial,
    Import,
    ProfileGeometry,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::StationOffset => "CREATEPOINTSTATIONOFFSET",
            Kind::Divide => "CREATEPOINTDIVIDEALIGN",
            Kind::Measure => "CREATEPOINTMEASUREALIGN",
            Kind::GeometryPoints => "CREATEPOINTATGEOMETRYPOINTS",
            Kind::Radial => "CREATEPOINTRADIALORPERP",
            Kind::Import => "CREATEPOINTIMPORTFROMFILE",
            Kind::ProfileGeometry => "CREATEPROFILEGEOMPOINTS",
        }
    }

    pub fn of(command: &str) -> Option<Kind> {
        Some(match command {
            "CREATEPOINTSTATIONOFFSET" => Kind::StationOffset,
            "CREATEPOINTDIVIDEALIGN" => Kind::Divide,
            "CREATEPOINTMEASUREALIGN" => Kind::Measure,
            "CREATEPOINTATGEOMETRYPOINTS" => Kind::GeometryPoints,
            "CREATEPOINTRADIALORPERP" => Kind::Radial,
            "CREATEPOINTIMPORTFROMFILE" => Kind::Import,
            "CREATEPROFILEGEOMPOINTS" => Kind::ProfileGeometry,
            _ => return None,
        })
    }

    /// The commands that ask which profile gives the elevations.
    fn asks_profile(self) -> bool {
        self != Kind::Import
    }
}

fn t(s: &'static str) -> String {
    crate::t!(s).into_owned()
}

/// A field of an imported file, or an indicator code compared with those
/// fields: data, read as written (no units, no arithmetic).
fn number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// The mark the drawing's units put after a station or coordinate: `m`
/// for meters, `'` for feet (measured: `0+50.00'` in a feet drawing).
pub fn unit_mark(insertion_units: i16) -> &'static str {
    match insertion_units {
        6 => "m",
        2 | 21 => "'",
        _ => "",
    }
}

/// A station as the reference writes it: hundreds, `+`, the rest with two
/// decimals (`4+35.24`, `-0+50.00`).
pub fn format_station(s: f64) -> String {
    format_station_with(s, 2)
}

/// A station with `places` decimals (measured: the station precision, `0+97.574189`
/// with 6 and `0+97.6` with 1).
pub fn format_station_with(s: f64, places: usize) -> String {
    let scale = 10i64.pow(places as u32);
    let total = (s.abs() * scale as f64).round() as i64;
    let sign = if s < 0.0 && total > 0 { "-" } else { "" };
    let units = total / scale;
    let whole = format!("{sign}{}+{:02}", units / 100, units % 100);
    if places == 0 { whole } else { format!("{whole}.{:0places$}", total % scale) }
}

/// A profile of the picked alignment: its PVIs (station, elevation, curve
/// length) and the polylines it is drawn as in each profile view.
#[derive(Clone)]
struct Profile {
    name: String,
    pvis: Vec<(f64, f64, f64)>,
    drawn: Vec<Vec<DVec2>>,
}

impl Profile {
    /// The elevation at `station`: the tangents, and a symmetric parabola
    /// over each PVI with a vertical curve. None outside the profile.
    fn elevation(&self, station: f64) -> Option<f64> {
        let (first, last) = (self.pvis.first()?, self.pvis.last()?);
        if station < first.0 - 1e-9 || station > last.0 + 1e-9 {
            return None;
        }
        let grade = |i: usize| {
            let (a, b) = (self.pvis[i], self.pvis[i + 1]);
            (b.1 - a.1) / (b.0 - a.0)
        };
        for i in 1..self.pvis.len().saturating_sub(1) {
            let (s, z, l) = self.pvis[i];
            let half = l / 2.0;
            if half > 0.0 && (s - half..=s + half).contains(&station) {
                let (g1, g2) = (grade(i - 1), grade(i));
                let x = station - (s - half);
                return Some(z - g1 * half + g1 * x + (g2 - g1) / (2.0 * l) * x * x);
            }
        }
        let i = self.pvis.partition_point(|p| p.0 <= station).clamp(1, self.pvis.len() - 1);
        let (a, b) = (self.pvis[i - 1], self.pvis[i]);
        Some(if b.0 > a.0 { a.1 + (b.1 - a.1) * (station - a.0) / (b.0 - a.0) } else { a.1 })
    }

    /// The profile's geometry points: its ends, a PVI without a vertical
    /// curve, and the start and end of every vertical curve (measured).
    fn geometry_stations(&self) -> Vec<f64> {
        let n = self.pvis.len();
        let mut out = Vec::new();
        for (i, &(s, _, l)) in self.pvis.iter().enumerate() {
            if i == 0 || i == n - 1 || l <= 0.0 {
                out.push(s);
            } else {
                out.extend([s - l / 2.0, s + l / 2.0]);
            }
        }
        out
    }
}

/// A stretch of the drawn line between undrawn parts: from distance `d0`
/// to `d1` along the drawn line, the raw station at `d0` (`None` past an
/// undrawn part whose length is not stored: not known).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    d0: f64,
    d1: f64,
    raw0: Option<f64>,
}

/// A part of the alignment the drawing does not draw (a transition of a
/// shape it does not decode): its raw stations at either end, where known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Undrawn {
    pub from: Option<f64>,
    pub to: Option<f64>,
}

/// The picked alignment: its plan geometry from its start, the station
/// there, its solved pieces and its profiles.
struct Alignment {
    /// The drawn line: its pieces end to end, a straight chord across each
    /// undrawn part.
    path: PlanarCurve,
    curve: Curve,
    start: f64,
    pieces: Vec<(document::classes::aec::civil::AlignmentPiece, f64, Vec<DVec2>)>,
    profiles: Vec<Profile>,
    /// Whether one of its profile views shows it.
    viewed: bool,
    /// Station equations: raw station, station ahead, +1 or -1 after it.
    equations: Vec<(f64, f64, f64)>,
    /// The drawn line's runs between undrawn parts, in order; one run from
    /// the start to the end when every part is drawn.
    runs: Vec<Run>,
    /// The undrawn parts, in order.
    undrawn: Vec<Undrawn>,
    /// Whether the last undrawn part ends the alignment.
    undrawn_at_end: bool,
}

impl Alignment {
    /// The length of the drawn line (across undrawn parts by their chords).
    fn length(&self) -> f64 {
        self.path.length()
    }

    /// The stations from the start to [`Alignment::end`]: the drawn line's
    /// length when every part is drawn.
    fn span(&self) -> f64 {
        if self.undrawn.is_empty() {
            self.length()
        } else {
            self.end() - self.start
        }
    }

    /// Whether the foot of `p` falls on an undrawn part (or past one whose
    /// length is not stored).
    fn foot_undrawn(&self, p: DVec2) -> bool {
        let d = crate::modules::civil::point_intersect::travelled_fraction(&self.curve, [p.x, p.y]) * self.length();
        !self.undrawn.is_empty() && self.raw_at(d).is_none()
    }

    /// The last raw station known: the alignment's end, or the start of the
    /// first undrawn part whose length is not stored.
    fn end(&self) -> f64 {
        if let Some(u) = self.undrawn.iter().find(|u| u.to.is_none()) {
            return u.from.unwrap_or(self.start);
        }
        match self.undrawn.last().filter(|_| self.undrawn_at_end) {
            Some(u) => u.to.unwrap_or(self.start),
            None => {
                let r = self.runs[self.runs.len() - 1];
                r.raw0.unwrap_or(self.start) + (r.d1 - r.d0)
            }
        }
    }

    /// The raw station at distance `d` along the drawn line; none on the
    /// chord across an undrawn part, or past one whose length is not
    /// stored.
    fn raw_at(&self, d: f64) -> Option<f64> {
        self.runs.iter().find(|r| (r.d0 - 1e-9..=r.d1 + 1e-9).contains(&d)).and_then(|r| r.raw0.map(|s| s + (d - r.d0)))
    }

    /// The distance along the drawn line of raw station `raw`, held to the
    /// alignment's ends; none within an undrawn part or where the stations
    /// are not known.
    fn distance_at(&self, raw: f64) -> Option<f64> {
        if self.undrawn.is_empty() {
            return Some((raw - self.start).clamp(0.0, self.length()));
        }
        let (first, last) = (self.runs[0], self.runs[self.runs.len() - 1]);
        if first.raw0 == Some(self.start) && raw < self.start {
            return Some(0.0);
        }
        if let Some(s) = last.raw0.filter(|_| !self.undrawn_at_end) {
            if raw > s + (last.d1 - last.d0) {
                return Some(self.length());
            }
        }
        self.runs.iter().find_map(|r| {
            let s = r.raw0?;
            (s - 1e-9..=s + (r.d1 - r.d0) + 1e-9).contains(&raw).then(|| (r.d0 + (raw - s)).clamp(r.d0, r.d1))
        })
    }

    /// The undrawn part `raw` lies in or past (one whose length is not
    /// stored), if any.
    fn undrawn_at(&self, raw: f64) -> Option<Undrawn> {
        self.undrawn.iter().copied().find(|u| match (u.from, u.to) {
            (Some(a), Some(b)) => raw > a + 1e-9 && raw < b - 1e-9,
            (Some(a), None) => raw > a + 1e-9,
            (None, _) => true,
        })
    }

    /// The station shown for a raw station (after the station equations).
    fn station(&self, raw: f64) -> f64 {
        match self.equations.iter().rev().find(|e| e.0 <= raw + 1e-9) {
            Some(&(r, ahead, dir)) => ahead + dir * (raw - r),
            None => raw,
        }
    }

    /// The station ranges between the equations: (first raw, last raw,
    /// station at the first raw, direction).
    fn regions(&self) -> Vec<(f64, f64, f64, f64)> {
        let mut out = Vec::new();
        let (mut raw, mut station, mut dir) = (self.start, self.start, 1.0);
        for &(r, ahead, d) in &self.equations {
            out.push((raw, r, station, dir));
            (raw, station, dir) = (r, ahead, d);
        }
        out.push((raw, self.end(), station, dir));
        out
    }

    /// The raw station of a typed station; none when it lies outside the
    /// alignment or in a gap an equation leaves (Station/Offset, measured).
    fn raw_of(&self, station: f64) -> Option<f64> {
        self.regions().into_iter().find_map(|(r0, r1, s0, dir)| {
            let raw = r0 + (station - s0) * dir;
            (r0 - 1e-9..=r1 + 1e-9).contains(&raw).then_some(raw)
        })
    }

    /// The raw station a station range prompt takes: in a gap, the range
    /// before it carries on (Measure and the station ranges, measured: with
    /// 0..100 then 1000.. a typed 150 is raw 150).
    fn raw_of_loose(&self, station: f64) -> f64 {
        self.raw_of(station).unwrap_or_else(|| {
            let regions = self.regions();
            let (r0, _, s0, dir) = regions
                .iter()
                .copied()
                .filter(|r| (station - r.2) * r.3 >= 0.0)
                .max_by(|a, b| a.2.total_cmp(&b.2))
                .unwrap_or(regions[0]);
            r0 + (station - s0) * dir
        })
    }

    fn contains(&self, station: f64) -> bool {
        (self.start - 1e-9..=self.end() + 1e-9).contains(&station) && self.undrawn_at(station).is_none()
    }

    fn tangent(&self, d: f64) -> DVec2 {
        let t = self.path.tangent_at(self.path.parameter_at_distance(d.clamp(0.0, self.length())));
        DVec2::new(t[0], t[1]).normalize_or_zero()
    }

    /// The point at `station`, `offset` to the right of the alignment;
    /// none within an undrawn part or where the stations are not known.
    fn at(&self, station: f64, offset: f64) -> Option<DVec3> {
        let d = self.distance_at(station)?;
        let p = self.path.point_at_distance(d);
        let t = self.tangent(d);
        Some(DVec3::new(p[0] + t.y * offset, p[1] - t.x * offset, 0.0))
    }

    /// The station and right offset of `p`; none when its foot falls
    /// beyond either end, on an undrawn part or where the stations are not
    /// known.
    fn station_offset(&self, p: DVec2) -> Option<(f64, f64)> {
        let len = self.length();
        let d = crate::modules::civil::point_intersect::travelled_fraction(&self.curve, [p.x, p.y]) * len;
        let foot = self.path.point_at_distance(d);
        let foot = DVec2::new(foot[0], foot[1]);
        let t = self.tangent(d);
        let v = p - foot;
        let at_end = d <= 1e-9 || d >= len - 1e-9;
        if at_end && v.length() > 1e-9 && v.normalize().dot(t).abs() > 1e-6 {
            return None;
        }
        Some((self.raw_at(d)?, v.dot(DVec2::new(t.y, -t.x))))
    }

    /// The station of a point near the alignment (its projection); none on
    /// an undrawn part or where the stations are not known.
    fn station_of(&self, p: DVec2) -> Option<f64> {
        self.raw_at(crate::modules::civil::point_intersect::travelled_fraction(&self.curve, [p.x, p.y]) * self.length())
    }

    /// What the undrawn parts mean for a command, one line each: a part of
    /// known length is passed over, one whose length is not stored ends the
    /// stations known; `show` writes a raw station as the command shows it.
    fn undrawn_notes(&self, show: &dyn Fn(f64) -> String) -> Vec<String> {
        let mut out = Vec::new();
        for u in &self.undrawn {
            match (u.from, u.to) {
                (Some(a), Some(b)) => out.push(crate::tf!("The alignment has a part that is not drawn from {} to {}: nothing is placed or read there.", show(a), show(b)).into_owned()),
                // Past the first part of unknown length nothing is known.
                (from, _) => {
                    out.push(crate::tf!("The alignment has a part that is not drawn from {} whose length is not stored: the stations after it are not known, and nothing is placed or read past it.", show(from.unwrap_or(self.start))).into_owned());
                    break;
                }
            }
        }
        out
    }

    /// The alignment's geometry points in the order the reference writes
    /// them, each with the station its elevation is read at: the start, at
    /// every piece after the first its start (a curve's centre first and its
    /// middle after it), the end; then over each curve group the spirals'
    /// PIs, the curve's PI and the group's PI where it differs (measured).
    fn geometry_points(&self) -> Vec<(DVec2, f64)> {
        use document::classes::aec::civil::AlignmentPiece as P;
        let n = self.pieces.len();
        // Each piece's ends and end tangents straight from its solved points:
        // a line's direction, a curve's tangent off its centre; a spiral takes
        // its neighbours' tangents (it meets a line and a curve tangentially).
        let mut centre = vec![None; n];
        let mut ends: Vec<(DVec2, DVec2, Option<DVec2>, Option<DVec2>)> = Vec::with_capacity(n);
        for (i, (kind, _, pts)) in self.pieces.iter().enumerate() {
            let (a, b) = (pts[0], pts[pts.len() - 1]);
            let chord = |u: DVec2, v: DVec2| (v - u).normalize_or_zero();
            let (ta, tb) = match kind {
                P::Line => (Some(chord(a, b)), Some(chord(a, b))),
                P::Curve => match circumcentre(a, pts[pts.len() / 2], b) {
                    Some(c) => {
                        centre[i] = Some(c);
                        let dir = (a - c).perp_dot(pts[1] - a).signum();
                        let t = |p: DVec2| (p - c).perp().normalize_or_zero() * dir;
                        (Some(t(a)), Some(t(b)))
                    }
                    None => (Some(chord(a, b)), Some(chord(a, b))),
                },
                _ => (None, None),
            };
            ends.push((a, b, ta, tb));
        }
        for i in 0..n {
            let (_, _, ta, tb) = ends[i];
            let pts = &self.pieces[i].2;
            let k = pts.len();
            let ta = ta.or_else(|| i.checked_sub(1).and_then(|j| ends[j].3)).unwrap_or_else(|| (pts[1] - pts[0]).normalize_or_zero());
            let tb = tb.or_else(|| ends.get(i + 1).and_then(|e| e.2)).unwrap_or_else(|| (pts[k - 1] - pts[k - 2]).normalize_or_zero());
            ends[i].2 = Some(ta);
            ends[i].3 = Some(tb);
        }
        let mut out = Vec::new();
        for (i, (kind, _, _)) in self.pieces.iter().enumerate() {
            let (a, b, _, _) = ends[i];
            let Some(s0) = self.station_of(a) else { continue };
            if let Some(c) = centre[i] {
                out.push((c, s0));
            }
            out.push((a, s0));
            if *kind == P::Curve {
                if let Some(mid) = self.station_of(b).map(|s1| (s0 + s1) / 2.0) {
                    if let Some(p) = self.at(mid, 0.0) {
                        out.push((DVec2::new(p.x, p.y), mid));
                    }
                }
            }
        }
        if let Some(s) = ends.last().and_then(|e| self.station_of(e.1).map(|s| (e.1, s))) {
            out.push(s);
        }
        // PIs: where the tangents at the two ends of a piece (or group) meet.
        let meet = |i: usize, j: usize| -> Option<DVec2> {
            let (p, u) = (ends[i].0, ends[i].2?);
            let (q, v) = (ends[j].1, ends[j].3?);
            let den = u.perp_dot(v);
            (den.abs() > 1e-12).then(|| p + u * ((q - p).perp_dot(v) / den))
        };
        let mut i = 0;
        while i < n {
            if self.pieces[i].0 == P::Line {
                i += 1;
                continue;
            }
            let group = i;
            while i < n && self.pieces[i].0 != P::Line {
                i += 1;
            }
            let group_pi = meet(group, i - 1);
            let mut curve_pi = None;
            for j in group..i {
                let Some(pi) = meet(j, j) else { continue };
                if self.pieces[j].0 == P::Curve {
                    curve_pi = Some(pi);
                    if group_pi.is_some_and(|g| g.distance(pi) > 1e-6) {
                        out.extend(self.station_of(pi).map(|s| (pi, s)));
                    }
                    if let Some(g) = group_pi {
                        out.extend(self.station_of(g).map(|s| (g, s)));
                    }
                } else {
                    out.extend(self.station_of(pi).map(|s| (pi, s)));
                }
            }
            if curve_pi.is_none() {
                if let Some(g) = group_pi {
                    out.extend(self.station_of(g).map(|s| (g, s)));
                }
            }
        }
        out
    }
}

/// The centre of the circle through three points; none when they are in line.
pub(crate) fn circumcentre(a: DVec2, b: DVec2, c: DVec2) -> Option<DVec2> {
    let (u, v) = (b - a, c - a);
    let d = 2.0 * u.perp_dot(v);
    (d.abs() > 1e-12).then(|| a + (u.perp() * v.length_squared() - v.perp() * u.length_squared()) / d)
}

/// A profile: its name, its points (station, elevation, curve length) and the
/// form its record names.
pub type ProfileOf = (String, Vec<(f64, f64, f64)>, Option<document::classes::aec::civil::ProfileForm>);

/// An alignment's profiles: name and PVIs (station, elevation, vertical
/// curve length); a surface profile gives its sampled points. By name
/// (measured: "EG - Surface (1)" comes before the older "Layout (1)").
/// Each profile of an alignment: its name, its points (station,
/// elevation, curve length) and the form its record names (design,
/// sampled from a surface, ...), when it reads.
pub fn alignment_profiles(document: &document::Document, alignment: u64) -> Vec<ProfileOf> {
    let mut profiles: Vec<ProfileOf> = document
        .entities()
        .filter_map(|e| match e {
            EntityType::Extended(x) => match &x.data {
                ExtendedEntityData::Civil(a) if a.dxf_name == "AECC_PROFILE" && a.decode().handles.contains(&alignment) => Some(a),
                _ => None,
            },
            _ => None,
        })
        .filter_map(|a| {
            let mut pvis = a.profile_pvis();
            if pvis.is_empty() {
                pvis = a.profile_surface_chain();
            }
            let pvis: Vec<(f64, f64, f64)> = pvis.iter().map(|p| (p.point.x, p.point.y, p.curve_length)).collect();
            (pvis.len() >= 2).then(|| (a.profile_name().unwrap_or_default(), pvis, a.profile_header().map(|h| h.form())))
        })
        .collect();
    profiles.sort_by_key(|p| logical_key(&p.0));
    profiles
}

/// The key of a name in a list ordered as the reference lists profiles:
/// letters without case, digit runs by value (P2 before P10).
fn logical_key(name: &str) -> String {
    let mut key = String::new();
    let mut digits = String::new();
    for c in name.to_lowercase().chars().chain(std::iter::once('\0')) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        if !digits.is_empty() {
            key.push_str(&format!("{:0>20}", digits));
            digits.clear();
        }
        key.push(c);
    }
    key
}

/// The elevation at `station` on a profile through `pvis` (station,
/// elevation, vertical curve length); none outside it.
pub fn profile_elevation(pvis: &[(f64, f64, f64)], station: f64) -> Option<f64> {
    Profile { name: String::new(), pvis: pvis.to_vec(), drawn: Vec::new() }.elevation(station)
}

/// The profiles of the alignment `handle`, and whether a profile view
/// shows it.
fn profiles_of(document: &document::Document, handle: u64) -> (Vec<Profile>, bool) {
    let mut profiles: Vec<(u64, Profile)> = Vec::new();
    let mut views = Vec::new();
    for e in document.entities() {
        let Some(a) = crate::entities::civil::civil_data(e) else { continue };
        let handles = a.decode().handles;
        if !handles.contains(&handle) {
            continue;
        }
        match a.dxf_name.as_str() {
            "AECC_PROFILE" => {
                let pvis: Vec<(f64, f64, f64)> = a.profile_pvis().iter().map(|p| (p.point.x, p.point.y, p.curve_length)).collect();
                if pvis.len() >= 2 {
                    let name = a.profile_name().unwrap_or_default();
                    profiles.push((e.common().handle.value(), Profile { name, pvis, drawn: Vec::new() }));
                }
            }
            "AECC_PROFILE_VIEW" => views.push((a.profile_view_frame(), handles)),
            _ => {}
        }
    }
    for (frame, handles) in &views {
        let Some(frame) = frame else { continue };
        for (h, p) in profiles.iter_mut().filter(|(h, _)| handles.contains(h)) {
            let _ = h;
            let mut run = Vec::new();
            let mut s = p.pvis[0].0;
            let end = p.pvis[p.pvis.len() - 1].0;
            while s <= end + 1e-9 {
                if let Some(z) = p.elevation(s) {
                    let d = frame.to_drawing(s, z);
                    run.push(DVec2::new(d.x, d.y));
                }
                s += ((end - p.pvis[0].0) / 200.0).max(1e-3);
            }
            p.drawn.push(run);
        }
    }
    (profiles.into_iter().map(|(_, p)| p).collect(), !views.is_empty())
}

#[derive(Clone)]
enum Step {
    Alignment,
    Profile,
    Station,
    Offset,
    Segments,
    StartStation,
    EndStation,
    Interval,
    Radial,
    Format,
    Delimiter,
    ElevationIndicator,
    StationIndicator,
    Description,
    Elevation(Option<String>),
}

/// The file formats and delimiters Import from File lists before asking.
fn formats() -> String {
    [
        t("1. Station, Offset"),
        t("2. Station, Offset, Elevation"),
        t("3. Station, Offset, Rod reading, HI"),
        t("4. Station, Offset, Description"),
        t("5. Station, Offset, Elevation, Description"),
        t("6. Station, Offset, Rod reading, HI, Description"),
    ]
    .join("\n")
}

fn delimiters() -> String {
    [t("1. Space"), t("2. Comma")].join("\n")
}

pub struct AlignmentPointCommand {
    kind: Kind,
    step: Step,
    picked: Option<EntityType>,
    alignment: Option<Alignment>,
    profile: Option<usize>,
    /// The view the profile is picked in (its pick box).
    context: Option<PointPickContext>,
    /// A station range prompt answered with a point: the distance to a
    /// second point is the station.
    first_point: Option<DVec3>,
    station: f64,
    start_station: f64,
    end_station: f64,
    offset: f64,
    segments: u32,
    interval: f64,
    queue: VecDeque<(DVec3, Option<f64>)>,
    description: Option<String>,
    /// Import: the file's text and the answers given.
    file: String,
    format: u8,
    comma: bool,
    elevation_indicator: f64,
    station_indicator: f64,
    /// The drawing is in metres: offsets and stations in messages carry `m`.
    metric: bool,
    /// The decimal places of the offset prompt's default: the drawing's
    /// unitless precision (measured: 8 and 1 places for 8 and 1).
    unitless: usize,
    /// Station and distance precisions of the station/offset report.
    station_places: usize,
    distance_places: usize,
}

impl AlignmentPointCommand {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            step: Step::Alignment,
            picked: None,
            context: None,
            first_point: None,
            alignment: None,
            profile: None,
            station: 0.0,
            start_station: 0.0,
            end_station: 0.0,
            offset: 0.0,
            segments: 1,
            interval: 10.0,
            queue: VecDeque::new(),
            description: None,
            file: String::new(),
            format: 0,
            comma: false,
            elevation_indicator: -99999.0,
            station_indicator: -99999.0,
            metric: false,
            unitless: 3,
            station_places: 2,
            distance_places: 3,
        }
    }

    /// Import from File: the picked file's text; the format is asked first.
    pub fn import(text: String) -> Self {
        Self { file: text, step: Step::Format, ..Self::new(Kind::Import) }
    }

    /// The line shown before the first prompt (the import's format menu).
    pub fn intro(&self) -> Option<String> {
        matches!(self.step, Step::Format).then(formats)
    }

    /// A station on a part of the alignment that is not drawn, or past one
    /// whose length is not stored.
    fn station_undrawn(&self, station: f64) -> String {
        let unit = if self.metric { "m" } else { "" };
        crate::tf!("Station {}: on a part of the alignment that is not drawn, or past one whose length is not stored.", format!("{}{unit}", format_station(station))).into_owned()
    }

    /// What the picked alignment's undrawn parts mean, as one message.
    fn undrawn_message(&self) -> Option<String> {
        let a = self.alignment.as_ref()?;
        let unit = if self.metric { "m" } else { "" };
        let notes = a.notes(&|s| format!("{}{unit}", format_station(s)));
        (!notes.is_empty()).then(|| notes.join("\n"))
    }

    fn station_outside(&self, station: f64) -> String {
        let unit = if self.metric { "m" } else { "" };
        crate::tf!("Station {}:  Either outside of the baseline limits, or within gap created by a station equation.", format!("{}{unit}", format_station(station))).into_owned()
    }

    /// The station shown for a raw station of the picked alignment.
    fn shown(&self, raw: f64) -> f64 {
        self.alignment.as_ref().map_or(raw, |a| a.station(raw))
    }

    fn profile(&self) -> Option<&Profile> {
        self.alignment.as_ref().zip(self.profile).and_then(|(a, i)| a.profiles.get(i))
    }

    /// The elevation the chosen profile gives at `station`.
    fn elevation_at(&self, station: f64) -> Option<f64> {
        self.profile().and_then(|p| p.elevation(station))
    }

    /// Asks the next queued point, or goes back to where more are made.
    fn next(&mut self) -> CmdResult {
        self.step = if !self.queue.is_empty() {
            Step::Description
        } else if self.kind == Kind::StationOffset {
            Step::Station
        } else {
            Step::Alignment
        };
        CmdResult::NeedPoint
    }

    fn queue_and_ask(&mut self, points: Vec<(DVec3, Option<f64>)>) -> CmdResult {
        self.queue.extend(points);
        self.next()
    }

    /// After the alignment and the profile: the first prompt of the kind.
    fn after_profile(&mut self) -> CmdResult {
        let Some(a) = &self.alignment else { return CmdResult::NeedPoint };
        self.start_station = a.start;
        self.end_station = a.end();
        self.step = match self.kind {
            Kind::Divide => Step::Segments,
            Kind::Radial => Step::Radial,
            Kind::StationOffset => Step::Station,
            _ => Step::StartStation,
        };
        match self.undrawn_message() {
            Some(m) => CmdResult::ReportMessage(m),
            None => CmdResult::NeedPoint,
        }
    }

    /// The stations at which a division or an interval places points.
    fn stations(&self) -> Vec<f64> {
        let Some(a) = &self.alignment else { return Vec::new() };
        match self.kind {
            Kind::Divide => {
                let n = self.segments.max(1);
                (0..=n).map(|i| a.start + a.span() * f64::from(i) / f64::from(n)).collect()
            }
            _ => {
                // Measured: the last interval is not shortened to the ending
                // station; the run steps past it once (100..160 by 50 gives 100,
                // 150, 200) but never beyond the alignment's end.
                let n = ((self.end_station - self.start_station) / self.interval - 1e-9).ceil().max(0.0);
                let last = a.start + a.span() + 1e-9;
                (0..=(n.min(100_000.0) as u32))
                    .map(|k| self.start_station + self.interval * f64::from(k))
                    .filter(|s| *s <= last)
                    .collect()
            }
        }
    }

    fn placed(&self, stations: Vec<f64>, offset: f64) -> Vec<(DVec3, Option<f64>)> {
        let Some(a) = &self.alignment else { return Vec::new() };
        // A station on an undrawn part places nothing (the notes said so).
        stations.into_iter().filter_map(|s| Some((a.at(s, offset)?, self.elevation_at(s)))).collect()
    }

    /// Import: every row of the file as a point (rows the alignment cannot
    /// place reported and skipped).
    fn imported(&self) -> (Vec<Imported>, Vec<String>) {
        let Some(a) = &self.alignment else { return (Vec::new(), Vec::new()) };
        let mut points = Vec::new();
        let mut lines = Vec::new();
        let same = |v: f64, indicator: f64| (v - indicator).abs() < 1e-9;
        for row in self.file.lines() {
            let fields: Vec<&str> = if self.comma { row.split(',').map(str::trim).collect() } else { row.split_whitespace().collect() };
            if fields.iter().all(|f| f.is_empty()) {
                continue;
            }
            let values = match self.format {
                2 | 5 => 3,
                3 | 6 => 4,
                _ => 2,
            };
            let mut nums = Vec::new();
            let mut bad = None;
            for i in 0..values {
                match fields.get(i).copied().filter(|f| !f.is_empty()) {
                    None => nums.push(0.0),
                    Some(f) => match number(f) {
                        Some(v) => nums.push(v),
                        None => {
                            bad = Some(f);
                            break;
                        }
                    },
                }
            }
            if let Some(f) = bad {
                lines.push(format!("{} ({f})", crate::tf!("Invalid characters found in input string '{}'.", f)));
                continue;
            }
            let (station, offset) = (nums[0], nums[1]);
            if same(station, self.station_indicator) {
                continue;
            }
            if a.undrawn_at(station).is_some() {
                lines.push(self.station_undrawn(station));
                continue;
            }
            if !a.contains(station) {
                lines.push(format!("{}   ({})", t("The specified station is not valid for this object."), fields[0]));
                continue;
            }
            let offset = if same(offset, self.station_indicator) { 0.0 } else { offset };
            let elevation = match self.format {
                2 | 5 => (!same(nums[2], self.elevation_indicator)).then_some(nums[2]),
                3 | 6 => (!same(nums[2], self.elevation_indicator) && !same(nums[3], self.elevation_indicator)).then(|| nums[3] - nums[2]),
                _ => None,
            };
            let description = matches!(self.format, 4..=6)
                .then(|| fields.get(values..).map(|rest| rest.join(if self.comma { "," } else { " " })).unwrap_or_default())
                .filter(|d| !d.is_empty());
            let Some(at) = a.at(station, offset) else { continue };
            points.push((at, description, elevation));
        }
        (points, lines)
    }

    /// A station typed at a starting or ending station prompt.
    fn station_given(&mut self, typed: &str, ending: bool) -> Option<CmdResult> {
        let default = if ending { self.end_station } else { self.start_station };
        let s = if typed.is_empty() { default } else {
            match length(typed) {
                Some(s) => s,
                None => return Some(CmdResult::ReportError(t("Invalid input"))),
            }
        };
        if s < 0.0 {
            return Some(CmdResult::ReportError(t("'Transparent Commands Station Property' validation error.  Please enter a positive value.")));
        }
        let a = self.alignment.as_ref()?;
        let s = if typed.is_empty() { s } else { a.raw_of_loose(s) };
        if a.undrawn_at(s).is_some() {
            return Some(CmdResult::ReportError(self.station_undrawn(self.shown(s))));
        }
        if !a.contains(s) || (ending && s < self.start_station - 1e-9) {
            return Some(CmdResult::ReportError(format!("{}  ", t("The specified station is not valid for this object."))));
        }
        if ending {
            self.end_station = s;
            return Some(match self.kind {
                Kind::Measure => {
                    self.step = Step::Offset;
                    CmdResult::NeedPoint
                }
                // At Geometry Points takes every geometry point whatever
                // the stations given (measured).
                Kind::GeometryPoints => {
                    let a = self.alignment.as_ref()?;
                    let points: Vec<(DVec3, Option<f64>)> =
                        a.geometry_points().into_iter().map(|(p, s)| (DVec3::new(p.x, p.y, 0.0), self.elevation_at(s))).collect();
                    self.queue_and_ask(points)
                }
                _ => {
                    // Profile Geometry Points: written at once, no prompts.
                    let (from, to) = (self.start_station, self.end_station);
                    let points: Vec<(DVec3, Option<String>, Option<f64>)> = self
                        .profile()
                        .map(|p| p.geometry_stations().into_iter().filter(|s| (from - 1e-9..=to + 1e-9).contains(s)).filter_map(|s| Some((a.at(s, 0.0)?, None, p.elevation(s)))).collect())
                        .unwrap_or_default();
                    self.step = Step::Alignment;
                    CmdResult::Edit(DocumentEdit::AddCogoPoints { points, lines: Vec::new(), done: false })
                }
            });
        }
        self.start_station = s;
        self.step = Step::EndStation;
        Some(CmdResult::NeedPoint)
    }
}

/// A point of the file: its place, its description and its elevation.
type Imported = (DVec3, Option<String>, Option<f64>);

impl AlignmentPointCommand {
    /// The number of segments typed; what to say when it is refused.
    fn segments_typed(&mut self, typed: &str) -> Option<CmdResult> {
        let n = if typed.is_empty() { i64::from(self.segments) } else {
            match whole(typed) {
                Some(n) => n,
                None => {
                    return Some(CmdResult::ReportError(t(
                        "'Generic Integer' validation error.  Please enter an integer.",
                    )))
                }
            }
        };
        if n <= 0 {
            return Some(CmdResult::ReportError(t("A positive value is required")));
        }
        self.segments = n as u32;
        self.step = Step::Offset;
        None
    }

    /// The number typed for the file's format or delimiter: a refusal or the
    /// next menu, or none once both are chosen.
    fn file_choice(&mut self, typed: &str) -> Option<CmdResult> {
        let integer = |typed: &str| -> Result<i64, String> {
            typed.parse::<i64>().map_err(|_| t("'Generic Integer' validation error.  Please enter an integer."))
        };
        let max = if matches!(self.step, Step::Format) { 6 } else { 2 };
        let menu = if matches!(self.step, Step::Format) { formats() } else { delimiters() };
        let n = match integer(typed) {
            Ok(n) if (1..=max).contains(&n) => n,
            Ok(_) => return Some(CmdResult::ReportError(format!("{}\n{menu}", t("Invalid input")))),
            Err(_) if typed.is_empty() => return Some(CmdResult::ReportError(format!("{}\n{menu}", t("Invalid input")))),
            Err(e) => return Some(CmdResult::ReportError(format!("{e}\n{menu}"))),
        };
        if matches!(self.step, Step::Format) {
            self.format = n as u8;
            self.step = Step::Delimiter;
            return Some(CmdResult::ReportMessage(delimiters()));
        }
        self.comma = n == 2;
        self.step = if matches!(self.format, 2 | 3 | 5 | 6) { Step::ElevationIndicator } else { Step::StationIndicator };
        None
    }
}

impl CadCommand for AlignmentPointCommand {
    fn point_field(&self) -> Option<crate::command::PointField> {
        match self.step {
            Step::Description => Some(crate::command::PointField::Description),
            Step::Elevation(_) => Some(crate::command::PointField::Elevation),
            _ => None,
        }
    }

    fn name(&self) -> &'static str {
        self.kind.name()
    }

    fn prompt(&self) -> String {
        match &self.step {
            Step::Alignment => t("Select alignment:"),
            Step::Profile => t("Select a profile or [None] <None>:"),
            Step::Station => t("Specify station along baseline:"),
            Step::Offset => crate::tf!("Specify an offset <{}>:", format!("{:.*}", self.unitless, self.offset)).into_owned(),
            Step::Segments => crate::tf!("Enter the number of segments <{}>:", self.segments).into_owned(),
            Step::StartStation | Step::EndStation if self.first_point.is_some() => {
                let default = if matches!(self.step, Step::EndStation) { self.end_station } else { self.start_station };
                crate::tf!("Specify second point <{}>:", format_station(self.shown(default))).into_owned()
            }
            Step::StartStation => crate::tf!("Starting station <{}>:", format_station(self.shown(self.start_station))).into_owned(),
            Step::EndStation => crate::tf!("Ending station <{}>:", format_station(self.shown(self.end_station))).into_owned(),
            Step::Interval => crate::tf!("Enter an interval <{}>:", format!("{:.*}", self.unitless, self.interval)).into_owned(),
            Step::Radial => t("Specify a point that is radial or perpendicular to the current alignment:"),
            Step::Format => t("Enter file format (1/2/3/4/5/6): <0>:"),
            Step::Delimiter => t("Enter a delimiter (1/2): <0>:"),
            Step::ElevationIndicator if matches!(self.format, 3 | 6) => crate::tf!("Enter an invalid indicator for Rod hi <{}>:", self.elevation_indicator).into_owned(),
            Step::ElevationIndicator => crate::tf!("Enter an invalid indicator for Elevation <{}>:", self.elevation_indicator).into_owned(),
            Step::StationIndicator => crate::tf!("Enter an invalid indicator for Station Offset <{}>:", self.station_indicator).into_owned(),
            Step::Description => crate::tf!("Enter a point description <{}>:", self.description.as_deref().unwrap_or(".")).into_owned(),
            Step::Elevation(_) => t("Specify a point elevation <.>:"),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            Step::Profile => vec![CmdOption::new("None", "N")],
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            Step::Alignment | Step::Profile | Step::Radial | Step::Station | Step::StartStation | Step::EndStation => InputKind::Point,
            _ => InputKind::FreeText,
        }
    }

    fn groups_undo(&self) -> bool {
        true
    }

    fn needs_entity_pick(&self) -> bool {
        matches!(self.step, Step::Alignment | Step::Profile)
    }

    fn on_entity_pick(&mut self, _handle: Handle, pick: DVec3) -> CmdResult {
        let picked = self.picked.take();
        match self.step {
            Step::Profile => {
                // Measured: a profile drawn within the pick box is taken; a
                // pick on anything else is refused by type, on empty space
                // nothing is selected (the profile prompt comes back).
                let p = DVec2::new(pick.x, pick.y);
                let tolerance = self.context.as_ref().and_then(|c| {
                    use crate::scene::view::projection::project_screen;
                    let a = project_screen(c.view, c.eye, c.bounds, pick)?;
                    let b = project_screen(c.view, c.eye, c.bounds, pick + DVec3::X)?;
                    let per_px = 1.0 / f64::from(((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt()).max(1e-12);
                    Some(f64::from(c.aperture_px) * per_px)
                });
                let nearest = self.alignment.as_ref().and_then(|a| {
                    a.profiles
                        .iter()
                        .enumerate()
                        .flat_map(|(i, pr)| pr.drawn.iter().flat_map(|run| run.windows(2)).map(move |w| (i, segment_distance(p, w[0], w[1]))))
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                });
                match nearest {
                    Some((i, d)) if tolerance.is_none_or(|t| d <= t) => {
                        self.profile = Some(i);
                        self.after_profile()
                    }
                    _ if picked.is_none() => CmdResult::ReportError(t("Nothing selected.")),
                    _ => CmdResult::ReportError(t("Selected entity must be of type: Profile")),
                }
            }
            _ => {
                if picked.is_none() || self.alignment.is_none() {
                    self.alignment = None;
                    return CmdResult::ReportError(t("ERROR: Invalid selection set!"));
                }
                self.profile = None;
                if self.kind == Kind::Import {
                    let (points, mut lines) = self.imported();
                    lines.splice(0..0, self.undrawn_message());
                    return CmdResult::Edit(DocumentEdit::AddCogoPoints { points, lines, done: true });
                }
                if self.alignment.as_ref().is_some_and(|a| self.kind.asks_profile() && a.viewed && !a.profiles.is_empty()) {
                    self.step = Step::Profile;
                    return CmdResult::NeedPoint;
                }
                self.after_profile()
            }
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            Step::Profile => self.on_entity_pick(Handle::NULL, pt),
            // Measured: a point at the station prompt gives the station it
            // projects to; past an equation that raw station is refused like
            // a station in its gap.
            Step::Station => {
                let Some(a) = &self.alignment else { return CmdResult::NeedPoint };
                if a.foot_undrawn(DVec2::new(pt.x, pt.y)) {
                    return CmdResult::ReportError(t("The point is across from a part of the alignment that is not drawn, or past one whose length is not stored."));
                }
                let Some((raw, _)) = a.station_offset(DVec2::new(pt.x, pt.y)) else { return CmdResult::NeedPoint };
                if a.raw_of(raw).is_none() {
                    return CmdResult::ReportError(self.station_outside(raw));
                }
                self.station = raw;
                self.step = Step::Offset;
                CmdResult::NeedPoint
            }
            // A station range prompt reads a distance: two points.
            Step::StartStation | Step::EndStation => match self.first_point.take() {
                None => {
                    self.first_point = Some(pt);
                    CmdResult::NeedPoint
                }
                Some(first) => {
                    let ending = matches!(self.step, Step::EndStation);
                    self.station_given(&first.truncate().distance(pt.truncate()).to_string(), ending).unwrap_or(CmdResult::NeedPoint)
                }
            },
            Step::Radial => {
                let Some(a) = &self.alignment else { return CmdResult::NeedPoint };
                // A point whose foot falls beyond the alignment is passed
                // over (measured); one on an undrawn part is refused.
                if a.foot_undrawn(DVec2::new(pt.x, pt.y)) {
                    return CmdResult::ReportError(t("The point is across from a part of the alignment that is not drawn, or past one whose length is not stored."));
                }
                let Some((station, offset)) = a.station_offset(DVec2::new(pt.x, pt.y)) else { return CmdResult::NeedPoint };
                // Measured: the foot's raw station is read back as a station,
                // so past an equation the point is refused like a station in
                // its gap.
                if a.raw_of(station).is_none() {
                    return CmdResult::ReportError(self.station_outside(station));
                }
                let Some(at) = a.at(station, 0.0) else { return CmdResult::NeedPoint };
                let elevation = self.elevation_at(station);
                let unit = if self.metric { "m" } else { "" };
                self.queue.push_back((at, elevation));
                self.next();
                CmdResult::ReportMessage(format!("{}\n{}", crate::tf!("Station: {}", format_station_with(station, self.station_places)), crate::tf!("Offset: {}", format!("{offset:.*}{unit}", self.distance_places))))
            }
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let typed = text.trim();
        let bad = || Some(CmdResult::ReportError(t("Invalid input")));
        match self.step.clone() {
            // A word at the alignment prompt picks nothing (measured).
            Step::Alignment if !typed.is_empty() && !typed.chars().any(|c| c.is_ascii_digit()) => {
                return Some(CmdResult::ReportError(crate::tr!("measurement", "angle-invalid-second")));
            }
            Step::Alignment | Step::Profile | Step::Radial | Step::Station | Step::StartStation | Step::EndStation
                if !typed.is_empty() && typed.chars().any(|c| c.is_ascii_digit()) && typed.contains(',') =>
            {
                return None
            }
            Step::Alignment => return None,
            Step::Radial => return bad(),
            Step::Profile => {
                let a = self.alignment.as_ref()?;
                let word = typed.to_lowercase();
                if typed.is_empty() || word == "n" || word == "none" {
                    self.profile = None;
                } else {
                    match a.profiles.iter().position(|p| p.name.to_lowercase() == word) {
                        Some(i) => self.profile = Some(i),
                        None => return Some(CmdResult::ReportError(t("Selected entity must be of type: Profile"))),
                    }
                }
                return Some(self.after_profile());
            }
            Step::Station => {
                if typed.is_empty() {
                    return Some(CmdResult::Done);
                }
                let Some(s) = length(typed) else { return bad() };
                let a = self.alignment.as_ref()?;
                let Some(raw) = a.raw_of(s) else {
                    return Some(CmdResult::ReportError(self.station_outside(s)));
                };
                if a.undrawn_at(raw).is_some() {
                    return Some(CmdResult::ReportError(self.station_undrawn(s)));
                }
                self.station = raw;
                self.step = Step::Offset;
            }
            Step::Offset => {
                let o = if typed.is_empty() { self.offset } else {
                    match length(typed) {
                        Some(o) => o,
                        None => return Some(CmdResult::ReportError(crate::tf!("Invalid characters found in input string '{}'.", typed).into_owned())),
                    }
                };
                self.offset = o;
                let points = match self.kind {
                    Kind::StationOffset => {
                        let a = self.alignment.as_ref()?;
                        a.at(self.station, o).map(|p| (p, self.elevation_at(self.station))).into_iter().collect()
                    }
                    Kind::Divide => self.placed(self.stations(), o),
                    _ => {
                        self.step = Step::Interval;
                        return Some(CmdResult::NeedPoint);
                    }
                };
                return Some(self.queue_and_ask(points));
            }
            Step::Segments => {
                if let Some(refusal) = self.segments_typed(typed) {
                    return Some(refusal);
                }
            }
            Step::StartStation | Step::EndStation if self.first_point.take().is_some() && typed.is_empty() => return self.station_given("", matches!(self.step, Step::EndStation)),
            Step::StartStation => return self.station_given(typed, false),
            Step::EndStation => return self.station_given(typed, true),
            Step::Interval => {
                let v = if typed.is_empty() { self.interval } else {
                    match length(typed) {
                        Some(v) => v,
                        None => return Some(CmdResult::ReportError(crate::tf!("Invalid characters found in input string '{}'.", typed).into_owned())),
                    }
                };
                if !(f64::EPSILON..=1e24).contains(&v) {
                    return Some(CmdResult::ReportError(t("Please enter a value greater than or equal to 2.220446E-16 and  less than or equal to 1.000000E+24")));
                }
                self.interval = v;
                let points = self.placed(self.stations(), self.offset);
                return Some(self.queue_and_ask(points));
            }
            Step::Format | Step::Delimiter => {
                if let Some(answer) = self.file_choice(typed) {
                    return Some(answer);
                }
            }
            Step::ElevationIndicator | Step::StationIndicator => {
                let v = if typed.is_empty() { None } else {
                    match number(typed) {
                        Some(v) => Some(v),
                        None => return bad(),
                    }
                };
                if matches!(self.step, Step::ElevationIndicator) {
                    if let Some(v) = v {
                        self.elevation_indicator = v;
                    }
                    self.step = Step::StationIndicator;
                } else {
                    if let Some(v) = v {
                        self.station_indicator = v;
                    }
                    self.step = Step::Alignment;
                }
            }
            Step::Description => {
                let d = match typed {
                    "" => self.description.clone(),
                    "." => None,
                    t => Some(t.to_string()),
                };
                self.description = d.clone();
                // A point the profile gives an elevation is not asked one.
                if let Some(&(at, Some(z))) = self.queue.front() {
                    self.queue.pop_front();
                    self.next();
                    return Some(CmdResult::Edit(DocumentEdit::AddCogoPoint { position: at, description: d, elevation: Some(z), echo: false, then: None }));
                }
                self.step = Step::Elevation(d);
            }
            Step::Elevation(d) => {
                let elevation = match typed {
                    "" | "." => None,
                    _ => match length(typed) {
                        Some(z) => Some(z),
                        None => return bad(),
                    },
                };
                let (at, _) = self.queue.pop_front()?;
                self.next();
                return Some(CmdResult::Edit(DocumentEdit::AddCogoPoint { position: at, description: d, elevation, echo: false, then: None }));
            }
        }
        Some(CmdResult::NeedPoint)
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Alignment => CmdResult::Done,
            // Enter at the radial point prompt goes back to the alignment.
            Step::Radial => {
                self.step = Step::Alignment;
                CmdResult::NeedPoint
            }
            _ => self.on_text_input("").unwrap_or(CmdResult::NeedPoint),
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        // Measured: Divide goes back one level (point → segments →
        // alignment); Measure and At Geometry Points leave a point prompt for
        // the alignment prompt, Radial leaves its point prompt for it; every
        // other prompt ends the command.
        self.queue.clear();
        match (self.kind, &self.step) {
            (Kind::Divide, Step::Description | Step::Elevation(_)) => {
                self.step = Step::Segments;
                CmdResult::ReportMessage(t("*Cancel*"))
            }
            (Kind::Divide, Step::Segments | Step::Offset)
            | (Kind::Measure | Kind::GeometryPoints, Step::Description | Step::Elevation(_))
            | (Kind::Radial, Step::Radial) => {
                self.step = Step::Alignment;
                CmdResult::ReportMessage(t("*Cancel*"))
            }
            _ => CmdResult::Cancel,
        }
    }

    fn selection_options(&self) -> Option<&dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_options_mut(&mut self) -> Option<&mut dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn scene_placement(&self) -> Option<&dyn crate::command::ScenePlacement> {
        Some(self)
    }

    fn scene_placement_mut(&mut self) -> Option<&mut dyn crate::command::ScenePlacement> {
        Some(self)
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }
}

impl crate::command::PickInjection for AlignmentPointCommand {
    fn inject_before_entity_pick(&self) -> bool {
        self.needs_entity_pick()
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked = Some(entity);
    }
    fn inject_picked_from(&mut self, document: &document::Document) {
        if !matches!(self.step, Step::Alignment) {
            return;
        }
        let Some(e) = self.picked.as_ref() else { return };
        let Some(mut alignment) = Alignment::of(e) else { return };
        let EntityType::Extended(x) = e else { return };
        self.metric = document.header.insertion_units == 6;
        let precision = document::classes::aec::civil::ambient_precision(document);
        self.unitless = precision.unitless.map_or(3, |p| p as usize);
        self.station_places = precision.station.map_or(2, |p| p as usize);
        self.distance_places = precision.distance.map_or(3, |p| p as usize);
        (alignment.profiles, alignment.viewed) = profiles_of(document, x.common.handle.value());
        self.alignment = Some(alignment);
    }
}

impl Alignment {
    /// Alignment `e`'s plan geometry, pieces and station equations; no
    /// profiles yet.
    fn of(e: &EntityType) -> Option<Alignment> {
        let curve = crate::modules::civil::point_intersect::alignment_curve(e)?;
        let EntityType::Extended(x) = e else { return None };
        let ExtendedEntityData::Civil(data) = &x.data else { return None };
        let Curve::Polyline(pl) = &curve else { return None };
        let mut lw = LwPolyline::new();
        lw.vertices = pl.vertices.iter().map(|v| LwVertex::with_bulge(Vector2::new(v.position[0], v.position[1]), v.bulge)).collect();
        let path = entity_curve(&EntityType::LwPolyline(lw))?;
        let drawn: Vec<_> = data.alignment_pieces_with_curvature().into_iter().filter(|(_, _, p)| p.len() >= 2).collect();
        let gaps = crate::entities::alignment_gaps::gaps(data, &drawn);
        let pieces: Vec<(document::classes::aec::civil::AlignmentPiece, f64, Vec<DVec2>)> =
            drawn.into_iter().map(|(k, c, p)| (k, c, p.iter().map(|v| DVec2::new(v.x, v.y)).collect())).collect();
        let equations = data.alignment_station_equations().into_iter().map(|e| (e.raw, e.ahead, if e.increasing { 1.0 } else { -1.0 })).collect();
        let start = data.alignment_start_station().unwrap_or(0.0);
        let (runs, undrawn, undrawn_at_end) = runs(pl, path.length(), start, &pieces, &gaps);
        Some(Alignment { path, curve, start, pieces, profiles: Vec::new(), viewed: false, equations, runs, undrawn, undrawn_at_end })
    }
}

/// The drawn line's runs between the undrawn parts `gaps`, and those parts
/// by raw station: a run starts at the station the one before it ends at,
/// plus the stored length of the part between them. `line` is the drawn
/// line (`length` long), its vertices the pieces' points.
fn runs(
    line: &ocs_geom::geom2d::Polyline,
    length: f64,
    start: f64,
    pieces: &[(document::classes::aec::civil::AlignmentPiece, f64, Vec<DVec2>)],
    gaps: &[crate::entities::alignment_gaps::Gap],
) -> (Vec<Run>, Vec<Undrawn>, bool) {
    if gaps.is_empty() {
        return (vec![Run { d0: 0.0, d1: length, raw0: Some(start) }], Vec::new(), false);
    }
    // The distance along the line at each vertex, measured as the line is.
    let mut along = vec![0.0];
    for i in 0..line.vertices.len().saturating_sub(1) {
        let step = match line.segment_arc(i) {
            Some(a) => (a.sweep * a.radius).abs(),
            None => DVec2::from(line.vertices[i].position).distance(DVec2::from(line.vertices[i + 1].position)),
        };
        along.push(along[i] + step);
    }
    // Held to the drawn line's own length (the same arcs, summed another way).
    let scale = if along[along.len() - 1] > 0.0 { length / along[along.len() - 1] } else { 1.0 };
    let distance_of = |p: DVec2| -> f64 {
        let i = (0..line.vertices.len()).min_by(|a, b| DVec2::from(line.vertices[*a].position).distance(p).total_cmp(&DVec2::from(line.vertices[*b].position).distance(p))).unwrap_or(0);
        along[i] * scale
    };
    let (mut runs, mut undrawn, mut at_end) = (Vec::new(), Vec::new(), false);
    let (mut d, mut raw) = (0.0, Some(start));
    for g in gaps {
        match g.after {
            None => {
                let to = raw.zip(g.length).map(|(r, l)| r + l);
                undrawn.push(Undrawn { from: raw, to });
                raw = to;
            }
            Some(k) if k + 1 == pieces.len() => {
                let from = raw.map(|r| r + (length - d));
                undrawn.push(Undrawn { from, to: from.zip(g.length).map(|(r, l)| r + l) });
                at_end = true;
            }
            Some(k) => {
                let (a, b) = (distance_of(pieces[k].2[pieces[k].2.len() - 1]), distance_of(pieces[k + 1].2[0]));
                runs.push(Run { d0: d, d1: a, raw0: raw });
                let from = raw.map(|r| r + (a - d));
                let to = from.zip(g.length).map(|(r, l)| r + l);
                undrawn.push(Undrawn { from, to });
                (d, raw) = (b, to);
            }
        }
    }
    runs.push(Run { d0: d, d1: length, raw0: raw });
    (runs, undrawn, at_end)
}

impl Alignment {
    /// What the undrawn parts mean, one line each, with the stations shown
    /// after the station equations and written by `show`.
    fn notes(&self, show: &dyn Fn(f64) -> String) -> Vec<String> {
        self.undrawn_notes(&|raw| show(self.station(raw)))
    }
}

/// What alignment `e`'s undrawn parts mean for a command, one line each
/// (none when every part is drawn), its stations shown after the station
/// equations and written by `show`.
pub fn undrawn_notes(e: &EntityType, show: &dyn Fn(f64) -> String) -> Vec<String> {
    Alignment::of(e).map(|a| a.notes(show)).unwrap_or_default()
}

/// Alignment `e` as a chainage and offset reader: for a point, its
/// station (after the station equations) and its offset, positive to the
/// right; none when the point is not square to the alignment (past
/// either end), or across from a part of it that is not drawn or past one
/// whose length is not stored ([`undrawn_notes`] says which).
pub fn station_offset_reader(e: &EntityType) -> Option<impl Fn(f64, f64) -> Option<(f64, f64)>> {
    let alignment = Alignment::of(e)?;
    Some(move |x: f64, y: f64| alignment.station_offset(DVec2::new(x, y)).map(|(raw, offset)| (alignment.station(raw), offset)))
}

/// An alignment as a reader of raw stations (before its station equations),
/// as its profiles keep them.
pub struct StationReader(Alignment);

impl StationReader {
    pub fn of(e: &EntityType) -> Option<Self> {
        Alignment::of(e).map(Self)
    }

    /// The station the alignment starts at.
    pub fn start(&self) -> f64 {
        self.0.start
    }

    /// The stations from its start to its end (or to the first part not
    /// drawn whose length is not stored).
    pub fn length(&self) -> f64 {
        self.0.span()
    }

    /// The station of the point of the alignment nearest to a point; none
    /// when that is on a part not drawn, or past one whose length is not
    /// stored.
    pub fn at(&self, x: f64, y: f64) -> Option<f64> {
        self.0.station_of(DVec2::new(x, y))
    }

    /// What its undrawn parts mean, one line each (see [`undrawn_notes`]).
    pub fn notes(&self, show: &dyn Fn(f64) -> String) -> Vec<String> {
        self.0.notes(show)
    }
}

/// What an alignment's report reads of it: its start station, its station
/// equations (raw station, station ahead, +1 or -1 after it) and its solved
/// pieces, each with the curvature a curve was solved with.
pub struct AlignmentParts {
    pub start: f64,
    pub equations: Vec<(f64, f64, f64)>,
    pub pieces: Vec<(document::classes::aec::civil::AlignmentPiece, f64, Vec<DVec2>)>,
}

/// Alignment `e`'s parts, read as every alignment command here reads them.
pub fn alignment_parts(e: &EntityType) -> Option<AlignmentParts> {
    Alignment::of(e).map(|a| AlignmentParts { start: a.start, equations: a.equations, pieces: a.pieces })
}

/// An alignment as the line a cut/fill map's labels are placed along. Its
/// chainages are the distance along it from its start station;
/// [`RoadLine::shown`] gives the station after the station equations.
pub struct RoadLine(Alignment);

impl RoadLine {
    pub fn of(e: &EntityType) -> Option<RoadLine> {
        Alignment::of(e).map(RoadLine)
    }

    pub fn shown(&self, chainage: f64) -> f64 {
        self.0.station(chainage)
    }

    /// The chainage of a station as read on the alignment (before
    /// [`RoadLine::shown`]); none outside it, in an equation's gap or on a
    /// part not drawn.
    pub fn chainage_of(&self, shown: f64) -> Option<f64> {
        self.0.raw_of(shown).filter(|raw| self.0.undrawn_at(*raw).is_none())
    }

    /// What its undrawn parts mean, one line each (see [`undrawn_notes`]).
    pub fn notes(&self, show: &dyn Fn(f64) -> String) -> Vec<String> {
        self.0.notes(show)
    }

    /// Whether chainage `chainage` is on a part not drawn, or past one
    /// whose length is not stored.
    pub fn undrawn_at(&self, chainage: f64) -> bool {
        self.0.undrawn_at(chainage).is_some()
    }

    /// The chainages known where parts not drawn start and end, rising;
    /// none when every part is drawn.
    pub fn undrawn_ends(&self) -> Vec<f64> {
        self.0.undrawn.iter().flat_map(|u| [u.from, u.to]).flatten().collect()
    }

    /// The chainages each part not drawn runs between, rising; one whose
    /// length is not stored runs on for ever (nothing past it is known).
    pub fn undrawn_spans(&self) -> Vec<(f64, f64)> {
        self.0.undrawn.iter().map(|u| (u.from.unwrap_or(f64::NEG_INFINITY), u.to.unwrap_or(f64::INFINITY))).collect()
    }

    /// The chainages where the station shown is a whole number of
    /// `interval`s, rising: within each run between station equations, so a
    /// station ahead of an equation starts its own count.
    pub fn round_chainages(&self, interval: f64) -> Vec<f64> {
        let mut out = Vec::new();
        if !(interval.is_finite() && interval > 0.0) {
            return out;
        }
        for (r0, r1, s0, dir) in self.0.regions() {
            let s1 = s0 + dir * (r1 - r0);
            let (lo, hi) = (s0.min(s1), s0.max(s1));
            let mut k = (lo / interval - 1e-9).ceil();
            while k * interval <= hi + 1e-9 {
                out.push(r0 + (k * interval - s0) * dir);
                k += 1.0;
            }
        }
        out.sort_by(f64::total_cmp);
        out
    }

    /// The chainages where the alignment's pieces meet (the ends of its
    /// lines, arcs and spirals), its start and end among them; where a part
    /// is not drawn, the chainages it starts and ends at.
    pub fn key_chainages(&self) -> Vec<f64> {
        // Each piece's first point measured on the alignment itself: the
        // pieces' points are chords of an arc, shorter than the arc.
        let mut out: Vec<f64> = self.0.pieces.iter().skip(1).filter_map(|(_, _, points)| points.first()).filter_map(|p| self.0.station_of(*p)).collect();
        if !self.0.undrawn.is_empty() {
            out.extend(self.0.undrawn.iter().flat_map(|u| [u.from, u.to]).flatten().filter(|s| *s > self.0.start && *s < self.0.end()));
            out.sort_by(f64::total_cmp);
            out.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        }
        out.insert(0, self.0.start);
        out.push(self.0.end());
        out
    }
}

impl crate::modules::civil::cutfill::alignment::Alignment for RoadLine {
    fn start(&self) -> f64 {
        self.0.start
    }

    fn end(&self) -> f64 {
        self.0.end()
    }

    fn at(&self, chainage: f64) -> Option<crate::modules::civil::cutfill::alignment::RoadPoint> {
        if chainage < self.0.start || chainage > self.0.end() {
            return None;
        }
        let p = self.0.at(chainage, 0.0)?;
        let t = self.0.tangent(self.0.distance_at(chainage)?);
        Some(crate::modules::civil::cutfill::alignment::RoadPoint { east: p.x, north: p.y, direction: [t.x, t.y] })
    }
}

impl crate::command::ScenePlacement for AlignmentPointCommand {
    fn wants_point_pick_context(&self) -> bool {
        matches!(self.step, Step::Profile)
    }
    fn set_point_pick_context(&mut self, context: Option<PointPickContext>) {
        self.context = context;
    }
}

impl crate::command::SelectionOptions for AlignmentPointCommand {
    fn selection_entity_filter(&self) -> Option<fn(&EntityType) -> bool> {
        match self.step {
            Step::Alignment => Some(|e| crate::modules::civil::point_intersect::alignment_curve(e).is_some()),
            _ => None,
        }
    }
}

fn segment_distance(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let t = if ab.length_squared() > 0.0 { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + ab * t)
}

inventory::submit!(crate::command::CommandRegistration {
    names: &[
        "CREATEPOINTSTATIONOFFSET",
        "CREATEPOINTDIVIDEALIGN",
        "CREATEPOINTMEASUREALIGN",
        "CREATEPOINTATGEOMETRYPOINTS",
        "CREATEPOINTRADIALORPERP",
        "CREATEPOINTIMPORTFROMFILE",
        "CREATEPROFILEGEOMPOINTS",
    ]
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stations_and_profile_elevations_as_measured() {
        assert_eq!(format_station(0.0), "0+00.00");
        assert_eq!(format_station(435.2352), "4+35.24");
        assert_eq!(format_station(9999.0), "99+99.00");
        assert_eq!(format_station(-50.0), "-0+50.00");
        // PVIs (0,100) (120,108, curve 60) (240,102): measured 106.844983
        // at 106.781875 and 107.136799 at 126.781875.
        let p = Profile { name: "PR1".into(), pvis: vec![(0.0, 100.0, 0.0), (120.0, 108.0, 60.0), (240.0, 102.0, 0.0)], drawn: Vec::new() };
        assert!((p.elevation(106.781875).unwrap() - 106.844983).abs() < 1e-5);
        assert!((p.elevation(126.781875).unwrap() - 107.136799).abs() < 1e-5);
        assert_eq!(p.elevation(250.0), None);
        assert_eq!(p.geometry_stations(), vec![0.0, 90.0, 150.0, 240.0]);
    }
}

/// The station of `p` on alignment `e`: its foot on the plan geometry,
/// from the alignment's start station (raw, before station equations);
/// none on a part not drawn, or past one whose length is not stored.
pub fn station_on(e: &EntityType, p: [f64; 2]) -> Option<f64> {
    Alignment::of(e)?.station_of(DVec2::new(p[0], p[1]))
}

/// Alignment `e`'s start and end stations (raw); the end is the last
/// station known when a part not drawn has no stored length.
pub fn station_range(e: &EntityType) -> Option<(f64, f64)> {
    let a = Alignment::of(e)?;
    Some((a.start, a.end()))
}

#[cfg(test)]
#[path = "point_alignment_gap_tests.rs"]
mod gap_tests;
