//! Traverses: the rows of the Traverse Editor, their geometry, the `.trv2`
//! file they are kept in, and the closure and adjustment of the Traverse
//! Adjustment window (Compass, Transit, Crandall, Grant Line and the angular
//! balance).
//!
//! Directions are math angles (radians, counter-clockwise from east) unless
//! a name says azimuth; coordinates are `(east, north)`.

use std::f64::consts::{PI, TAU};

/// The Traverse Editor's and Traverse Adjustment's settings, kept between
/// sessions.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub label_auto_scale: bool,
    pub decimal_dms: bool,
    pub overwrite: bool,
    pub erase_on_new: bool,
    pub erase_on_open: bool,
    pub erase_on_load: bool,
    pub erase_on_close: bool,
    /// Draw: 0 points and lines, 1 points, 2 lines.
    pub draw: u8,
    /// Zoom: 0 extents, 1 current row, 2 none.
    pub zoom: u8,
    pub arcs: bool,
    /// The last traverse the adjustment window took.
    pub adjust_source: String,
    pub include: [bool; 4],
    pub default_method: u8,
    pub colors: [[u8; 3]; 4],
    pub angular_color: [u8; 3],
    pub at_pi: bool,
    /// "Extend tangents to PI" (used with adjusting at the PI).
    pub extend_tangents: bool,
    pub angular: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            label_auto_scale: true,
            decimal_dms: true,
            overwrite: false,
            erase_on_new: false,
            erase_on_open: false,
            erase_on_load: false,
            erase_on_close: false,
            draw: 0,
            zoom: 0,
            arcs: true,
            adjust_source: String::new(),
            include: [true; 4],
            default_method: 0,
            colors: Method::ALL.map(|m| m.color()),
            angular_color: ANGULAR_COLOR,
            at_pi: false,
            extend_tangents: true,
            angular: false,
        }
    }
}

/// The kind of a traverse row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Side {
    Point,
    #[default]
    Line,
    ChordArc,
    RadialArc,
    SideShot,
}

impl Side {
    pub const ALL: [Side; 5] = [Side::Point, Side::Line, Side::ChordArc, Side::RadialArc, Side::SideShot];

    /// The name the editor and the file use.
    pub fn name(self) -> &'static str {
        match self {
            Side::Point => "Point",
            Side::Line => "Line",
            Side::ChordArc => "Chord Arc",
            Side::RadialArc => "Radial Arc",
            Side::SideShot => "Side Shot",
        }
    }

    pub fn from_name(s: &str) -> Option<Side> {
        Side::ALL.into_iter().find(|k| k.name().eq_ignore_ascii_case(s.trim()))
    }

    pub fn is_arc(self) -> bool {
        matches!(self, Side::ChordArc | Side::RadialArc)
    }
}

/// The editable cells of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cell {
    Side,
    Occupied,
    Angle,
    Distance,
    Radial,
    Radius,
    Delta,
    Length,
    Name,
    Description,
}

impl Cell {
    pub const ALL: [Cell; 10] = [
        Cell::Side,
        Cell::Occupied,
        Cell::Angle,
        Cell::Distance,
        Cell::Radial,
        Cell::Radius,
        Cell::Delta,
        Cell::Length,
        Cell::Name,
        Cell::Description,
    ];

    /// Whether a row of `side` takes this cell (measured: the others are
    /// read-only and blank).
    pub fn editable(self, side: Side) -> bool {
        match self {
            Cell::Side | Cell::Name | Cell::Description => true,
            Cell::Occupied => side == Side::Point,
            Cell::Angle => side != Side::RadialArc,
            Cell::Distance => matches!(side, Side::Line | Side::SideShot | Side::ChordArc),
            Cell::Radial => side == Side::RadialArc,
            Cell::Radius | Cell::Delta | Cell::Length => side.is_arc(),
        }
    }
}

/// One row of a traverse as typed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub side: Side,
    pub occupied: String,
    pub angle: String,
    pub distance: String,
    pub radial: String,
    pub radius: String,
    pub delta: String,
    pub length: String,
    pub name: String,
    pub description: String,
    /// A Chord Arc's chord worked out from its radius and length (measured:
    /// kept, not shown, and solved with whatever is typed next).
    pub chord: Option<f64>,
}

impl Row {
    pub fn get(&self, c: Cell) -> &str {
        match c {
            Cell::Side => self.side.name(),
            Cell::Occupied => &self.occupied,
            Cell::Angle => &self.angle,
            Cell::Distance => &self.distance,
            Cell::Radial => &self.radial,
            Cell::Radius => &self.radius,
            Cell::Delta => &self.delta,
            Cell::Length => &self.length,
            Cell::Name => &self.name,
            Cell::Description => &self.description,
        }
    }

    pub fn set(&mut self, c: Cell, v: String) {
        match c {
            Cell::Side => {
                if let Some(s) = Side::from_name(&v) {
                    self.side = s;
                }
            }
            Cell::Occupied => self.occupied = v,
            Cell::Angle => self.angle = v,
            Cell::Distance => self.distance = v,
            Cell::Radial => self.radial = v,
            Cell::Radius => self.radius = v,
            Cell::Delta => self.delta = v,
            Cell::Length => self.length = v,
            Cell::Name => self.name = v,
            Cell::Description => self.description = v,
        }
    }

    /// Whether nothing but the side has been typed.
    pub fn is_blank(&self) -> bool {
        [&self.occupied, &self.angle, &self.distance, &self.radial, &self.radius, &self.delta, &self.length, &self.name, &self.description]
            .iter()
            .all(|s| s.trim().is_empty())
    }
}

/// Why a row has no solution.
#[derive(Debug, Clone, PartialEq)]
pub enum RowError {
    /// A cell's value does not read ("Invalid input: check the red cell").
    Invalid(Cell),
    RadiusTooSmall,
    ArcTooLong,
    ArcTooShort,
    /// The occupied point names a point the traverse sets later.
    Circular { name: String, row: usize },
}

impl RowError {
    pub fn message(&self) -> String {
        match self {
            RowError::Invalid(_) => "Invalid input: check the red cell".into(),
            RowError::RadiusTooSmall => "No solution found: radius too small".into(),
            RowError::ArcTooLong => "No solution found: arc length too long".into(),
            RowError::ArcTooShort => "No solution found: arc length too short".into(),
            RowError::Circular { name, row } => {
                format!("{name} creates a circular reference with the point {name} set on row {} that needs to be corrected.", row + 1)
            }
        }
    }

    /// The cell shown red.
    pub fn cell(&self) -> Cell {
        match self {
            RowError::Invalid(c) => *c,
            RowError::RadiusTooSmall => Cell::Radius,
            RowError::ArcTooLong | RowError::ArcTooShort => Cell::Length,
            RowError::Circular { .. } => Cell::Occupied,
        }
    }
}

/// The solved geometry of a row.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Solved {
    /// Where the row starts (its occupied station; a Point row's own point).
    pub start: [f64; 2],
    /// The row's point.
    pub end: [f64; 2],
    /// Arc bulge from start to end (0 for a line), as a polyline stores it.
    pub bulge: f64,
    /// Direction of the row's chord (a Point row's: the way it looks back from).
    pub direction: f64,
    /// Values an arc row works out from those typed (radius, Δ degrees, length, chord).
    pub radius: f64,
    pub delta: f64,
    pub length: f64,
    pub chord: f64,
    /// Center of an arc.
    pub center: Option<[f64; 2]>,
}

/// One row's outcome.
pub type RowResult = Result<Solved, RowError>;

/// How the editor reads typed angles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AngleFormat {
    /// `45.3` is 45°30' (degrees, then two digits of minutes and seconds).
    #[default]
    DecimalDms,
    Decimal,
}

/// An angle as the editor reads it: decimal dms (`89.595` = 89°59'50"),
/// decimal degrees, or `d°m's"`. Degrees.
pub fn parse_angle(text: &str, format: AngleFormat) -> Option<f64> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if t.contains('°') || t.contains('\'') || t.contains('"') || t.contains('d') {
        return parse_symbols(t);
    }
    let v: f64 = t.parse().ok().filter(|v: &f64| v.is_finite())?;
    match format {
        AngleFormat::Decimal => Some(v),
        AngleFormat::DecimalDms => Some(decimal_dms(t, v)),
    }
}

/// `DD.MMSSsss` to degrees.
fn decimal_dms(text: &str, value: f64) -> f64 {
    let neg = value < 0.0 || text.starts_with('-');
    let body = text.trim_start_matches(['-', '+']);
    let (whole, frac) = body.split_once('.').unwrap_or((body, ""));
    let d: f64 = whole.parse().unwrap_or(0.0);
    let mut digits: String = frac.chars().filter(|c| c.is_ascii_digit()).collect();
    while digits.len() < 4 {
        digits.push('0');
    }
    let m: f64 = digits[..2].parse().unwrap_or(0.0);
    let s: f64 = format!("{}.{}", &digits[2..4], &digits[4..]).parse().unwrap_or(0.0);
    let v = d + m / 60.0 + s / 3600.0;
    if neg { -v } else { v }
}

/// `90°00'00"`, `45d30'`, `-90°`.
fn parse_symbols(t: &str) -> Option<f64> {
    let neg = t.starts_with('-');
    let body = t.trim_start_matches(['-', '+']).replace('d', "°");
    let mut total = 0.0;
    let mut rest = body.as_str();
    for (mark, scale) in [('°', 1.0), ('\'', 60.0), ('"', 3600.0)] {
        if let Some((n, r)) = rest.split_once(mark) {
            let n = n.trim();
            if !n.is_empty() {
                total += n.parse::<f64>().ok()? / scale;
            }
            rest = r;
        }
    }
    if !rest.trim().is_empty() {
        total += rest.trim().parse::<f64>().ok()?;
    }
    Some(if neg { -total } else { total })
}

/// A bearing (`N 45°30' E`, `N45E`, `S45.3W`, `N`, `E`) as a math direction.
pub fn parse_bearing(text: &str, format: AngleFormat) -> Option<f64> {
    let t = text.trim().to_ascii_uppercase();
    let mut chars = t.chars();
    let first = chars.next()?;
    if t.len() == 1 {
        return match first {
            'N' => Some(PI / 2.0),
            'E' => Some(0.0),
            'S' => Some(1.5 * PI),
            'W' => Some(PI),
            _ => None,
        };
    }
    let last = t.chars().last()?;
    if !matches!(first, 'N' | 'S') || !matches!(last, 'E' | 'W') {
        return None;
    }
    let inner = t[1..t.len() - 1].trim();
    let a = if inner.is_empty() { 0.0 } else { parse_angle(&inner.replace('D', "d").to_lowercase(), format)? };
    if !(0.0..=90.0).contains(&a) {
        return None;
    }
    let azimuth = match (first, last) {
        ('N', 'E') => a,
        ('S', 'E') => 180.0 - a,
        ('S', 'W') => 180.0 + a,
        _ => 360.0 - a,
    };
    Some(norm((90.0 - azimuth).to_radians()))
}

/// An angle in [0, 2π).
pub fn norm(a: f64) -> f64 {
    let r = a.rem_euclid(TAU);
    if r >= TAU { 0.0 } else { r }
}

/// The azimuth (degrees, clockwise from north) of a math direction.
pub fn azimuth(direction: f64) -> f64 {
    (90.0 - direction.to_degrees()).rem_euclid(360.0)
}

/// A bearing as the adjustment window writes it: `N 89°59'55" E`, whole
/// seconds, unpadded; a cardinal direction alone (`E`, `S`).
pub fn bearing_text(direction: f64) -> String {
    bearing_with(direction, false)
}

/// A bearing as the editor's labels write it: `S 45°00'00" W`.
pub fn bearing_label(direction: f64) -> String {
    bearing_with(direction, true)
}

fn bearing_with(direction: f64, padded: bool) -> String {
    let total = (azimuth(direction) * 3600.0).round() as i64 % (360 * 3600);
    let (ns, ew, b) = match total {
        0 => return "N".into(),
        t if t == 90 * 3600 => return "E".into(),
        t if t == 180 * 3600 => return "S".into(),
        t if t == 270 * 3600 => return "W".into(),
        t if t < 90 * 3600 => ('N', 'E', t),
        t if t < 180 * 3600 => ('S', 'E', 180 * 3600 - t),
        t if t < 270 * 3600 => ('S', 'W', t - 180 * 3600),
        t => ('N', 'W', 360 * 3600 - t),
    };
    if padded {
        format!("{ns} {:02}°{:02}'{:02}\" {ew}", b / 3600, b / 60 % 60, b % 60)
    } else {
        format!("{ns} {}°{}'{}\" {ew}", b / 3600, b / 60 % 60, b % 60)
    }
}

/// `90°00'00"` for Δ.
pub fn dms_text(degrees: f64) -> String {
    let total = (degrees.abs() * 3600.0).round() as i64;
    let sign = if degrees < 0.0 && total > 0 { "-" } else { "" };
    format!("{sign}{}°{:02}'{:02}\"", total / 3600, total / 60 % 60, total % 60)
}

/// A distance, radius or arc length cell: a length in the drawing's unit
/// (`2.5m`, `=10/4`).
pub fn number(text: &str) -> Option<f64> {
    crate::entities::common::parse_typed_length(text).filter(|v| v.is_finite())
}

fn at(p: [f64; 2], dir: f64, d: f64) -> [f64; 2] {
    [p[0] + d * dir.cos(), p[1] + d * dir.sin()]
}

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    let d = sub(b, a);
    d[0].hypot(d[1])
}

fn dir(a: [f64; 2], b: [f64; 2]) -> f64 {
    let d = sub(b, a);
    d[1].atan2(d[0])
}

/// Where an occupied point cell points: `X,Y` (east, north), or a point
/// named in the traverse or the drawing.
pub fn parse_xy(text: &str) -> Option<[f64; 2]> {
    let parts: Vec<&str> = text.split([',', '\t']).collect();
    match parts[..] {
        // A coordinate may carry its unit ("1009.9924m").
        [x, y] => Some([number(x.trim().trim_end_matches(['m', '\'']))?, number(y.trim().trim_end_matches(['m', '\'']))?]),
        _ => None,
    }
}

/// Solves the rows top to bottom. `lookup` finds a drawing point by its
/// number or name. A row that does not solve stops the rows after it
/// (`None`: not reached).
pub fn solve(rows: &[Row], format: AngleFormat, lookup: &dyn Fn(&str) -> Option<[f64; 2]>) -> Vec<Option<RowResult>> {
    let mut out: Vec<Option<RowResult>> = vec![None; rows.len()];
    // The station the next row leaves from and the direction it looks back.
    let mut station: Option<[f64; 2]> = None;
    let mut back = 0.0_f64;
    for (k, row) in rows.iter().enumerate() {
        if row.is_blank() && row.side != Side::Point {
            continue;
        }
        let r = solve_row(rows, &out, k, row, format, lookup, station, back);
        match &r {
            Ok(s) => match row.side {
                Side::Point => {
                    station = Some(s.end);
                    back = s.direction;
                }
                Side::SideShot => {}
                Side::ChordArc if parse_value(&row.radius).is_some_and(|r| r < 0.0) => {
                    // ponytail: measured, a negative radius leaves the next row
                    // looking back along the chord the other way (the reference's
                    // own inconsistency); kept as measured.
                    station = Some(s.end);
                    back = s.direction;
                }
                // After a radial arc the next row looks back toward the arc's
                // centre (measured: S, R30, Δ90 then angle 0 runs west).
                Side::RadialArc if s.center.is_some() => {
                    station = Some(s.end);
                    back = dir(s.end, s.center.unwrap_or(s.end));
                }
                _ => {
                    station = Some(s.end);
                    back = norm(s.direction + PI);
                }
            },
            Err(_) => {
                out[k] = Some(r);
                break;
            }
        }
        out[k] = Some(r);
    }
    out
}

fn parse_value(t: &str) -> Option<f64> {
    number(t)
}

/// A direction cell: a bearing (absolute) or an angle turned clockwise from
/// the back sight `back`.
fn turned(text: &str, format: AngleFormat, back: f64) -> Option<f64> {
    if let Some(b) = parse_bearing(text, format) {
        return Some(b);
    }
    let a = parse_angle(text, format)?;
    Some(norm(back - a.to_radians()))
}

#[allow(clippy::too_many_arguments)]
fn solve_row(
    rows: &[Row],
    done: &[Option<RowResult>],
    k: usize,
    row: &Row,
    format: AngleFormat,
    lookup: &dyn Fn(&str) -> Option<[f64; 2]>,
    station: Option<[f64; 2]>,
    back: f64,
) -> RowResult {
    use RowError::Invalid;
    match row.side {
        Side::Point => {
            let occ = row.occupied.trim();
            let p = if let Some(p) = parse_xy(occ) {
                p
            } else if occ.is_empty() {
                return Err(Invalid(Cell::Occupied));
            } else if let Some(later) = rows.iter().enumerate().skip(k).find(|(_, r)| r.name.trim().eq_ignore_ascii_case(occ)).map(|(j, _)| j) {
                return Err(RowError::Circular { name: occ.to_string(), row: later });
            } else if let Some(p) = (0..k).rev().find(|&j| rows[j].name.trim().eq_ignore_ascii_case(occ)).and_then(|j| done[j].as_ref()).and_then(|r| r.as_ref().ok()).map(|s| s.end) {
                p
            } else {
                lookup(occ).ok_or(Invalid(Cell::Occupied))?
            };
            // The back sight: a drawing angle (or a bearing); none looks east.
            let a = row.angle.trim();
            let direction = if a.is_empty() {
                0.0
            } else if let Some(b) = parse_bearing(a, format) {
                b
            } else {
                norm(parse_angle(a, format).ok_or(Invalid(Cell::Angle))?.to_radians())
            };
            Ok(Solved { start: p, end: p, direction, ..Default::default() })
        }
        Side::Line | Side::SideShot => {
            let s = station.ok_or(Invalid(Cell::Angle))?;
            let d = turned(&row.angle, format, back).ok_or(Invalid(Cell::Angle))?;
            let len = number(&row.distance).ok_or(Invalid(Cell::Distance))?;
            Ok(Solved { start: s, end: at(s, d, len), direction: d, chord: len, length: len, ..Default::default() })
        }
        Side::ChordArc => {
            let s = station.ok_or(Invalid(Cell::Angle))?;
            let d = turned(&row.angle, format, back).ok_or(Invalid(Cell::Angle))?;
            let chord = number(&row.distance).or(row.chord);
            let radius = number(&row.radius);
            let delta = (!row.delta.trim().is_empty()).then(|| parse_angle(&row.delta, format)).flatten();
            let length = number(&row.length);
            let (c, r, dl) = match (chord, radius, delta, length) {
                (Some(c), Some(r), _, _) if r != 0.0 => {
                    if c.abs() > 2.0 * r.abs() + 1e-12 {
                        return Err(RowError::RadiusTooSmall);
                    }
                    (c, r, 2.0 * (c / (2.0 * r.abs())).clamp(-1.0, 1.0).asin().to_degrees())
                }
                (Some(c), _, Some(dl), _) if dl != 0.0 => (c, c / (2.0 * (dl.to_radians() / 2.0).sin()), dl.abs()),
                (Some(c), _, _, Some(l)) => {
                    if l < c.abs() {
                        return Err(RowError::ArcTooShort);
                    }
                    if l > c.abs() * PI / 2.0 {
                        return Err(RowError::ArcTooLong);
                    }
                    // Solve sin(x)/x = c/l for x = Δ/2.
                    let q = c.abs() / l;
                    let mut x = 1.0_f64;
                    for _ in 0..60 {
                        let f = x.sin() / x - q;
                        let df = (x * x.cos() - x.sin()) / (x * x);
                        if df.abs() < 1e-15 {
                            break;
                        }
                        x = (x - f / df).clamp(1e-9, PI / 2.0);
                    }
                    let r = c.abs() / (2.0 * x.sin());
                    (c, r, (2.0 * x).to_degrees())
                }
                (None, Some(r), Some(dl), _) if r != 0.0 => (2.0 * r.abs() * (dl.to_radians() / 2.0).sin(), r, dl.abs()),
                // Measured: radius + arc length (no chord) gives the chord to
                // three places, then Δ from that chord and the radius.
                (None, Some(r), _, Some(l)) if r != 0.0 && l > 0.0 => {
                    let c = (2.0 * r.abs() * (l / (2.0 * r.abs())).sin() * 1000.0).round() / 1000.0;
                    (c, r, 2.0 * (c / (2.0 * r.abs())).clamp(-1.0, 1.0).asin().to_degrees())
                }
                (None, ..) => return Err(Invalid(Cell::Distance)),
                (_, Some(_), ..) => return Err(Invalid(Cell::Radius)),
                _ => return Err(Invalid(Cell::Radius)),
            };
            let sign = if r < 0.0 { -1.0 } else { 1.0 };
            let end = at(s, d, c);
            let len = r.abs() * dl.to_radians();
            // Positive radius curves clockwise (to the right).
            let bulge = -sign * (dl.to_radians() / 4.0).tan();
            let mid = [(s[0] + end[0]) / 2.0, (s[1] + end[1]) / 2.0];
            let h = (r * r - c * c / 4.0).max(0.0).sqrt();
            let center = at(mid, d - sign * PI / 2.0, h);
            Ok(Solved { start: s, end, bulge, direction: d, radius: r, delta: sign * dl, length: len, chord: c, center: Some(center) })
        }
        Side::RadialArc => {
            let s = station.ok_or(Invalid(Cell::Radial))?;
            let u = turned(&row.radial, format, back).ok_or(Invalid(Cell::Radial))?;
            let r = number(&row.radius).filter(|r| *r != 0.0).ok_or(Invalid(Cell::Radius))?;
            let dl = match (row.delta.trim().is_empty(), number(&row.length)) {
                (false, _) => parse_angle(&row.delta, format).ok_or(Invalid(Cell::Delta))?,
                (true, Some(l)) => (l / r.abs()).to_degrees(),
                _ => return Err(Invalid(Cell::Delta)),
            };
            let center = at(s, u, r);
            let (sx, sy) = (s[0] - center[0], s[1] - center[1]);
            let t = -dl.to_radians();
            let end = [center[0] + sx * t.cos() - sy * t.sin(), center[1] + sx * t.sin() + sy * t.cos()];
            let bulge = -(dl.to_radians() / 4.0).tan();
            let c = dist(s, end);
            Ok(Solved { start: s, end, bulge, direction: dir(s, end), radius: r, delta: dl, length: r.abs() * dl.to_radians().abs(), chord: c, center: Some(center) })
        }
    }
}

/// The traverse's polyline: the stations from the first Point on (side
/// shots left out), with bulges. Several Point rows start new runs.
pub fn polylines(rows: &[Row], solved: &[Option<RowResult>], arcs: bool) -> Vec<Vec<([f64; 2], f64)>> {
    let mut runs: Vec<Vec<([f64; 2], f64)>> = Vec::new();
    for (row, r) in rows.iter().zip(solved) {
        let Some(Ok(s)) = r else { continue };
        match row.side {
            Side::Point => runs.push(vec![(s.end, 0.0)]),
            Side::SideShot => {}
            _ => {
                if let Some(run) = runs.last_mut() {
                    if let Some(last) = run.last_mut() {
                        last.1 = if arcs { s.bulge } else { 0.0 };
                    }
                    run.push((s.end, 0.0));
                }
            }
        }
    }
    runs.retain(|r| r.len() > 1);
    runs
}

// ── .trv2 files ─────────────────────────────────────────────────────────

/// The first line of a `.trv2` file.
pub const HEADER: &str = "TrvFileHeader,Version=2";

#[derive(Debug, Clone, PartialEq)]
pub struct TrvFile {
    pub metric: bool,
    pub format: AngleFormat,
    pub rows: Vec<Row>,
}

/// Why a file does not load.
#[derive(Debug, Clone, PartialEq)]
pub enum TrvError {
    Header,
}

/// Reads a `.trv2` file's text: the header, then one row per line (side,
/// angle, distance, occupied, radial, radius, Δ, length, —, name,
/// description); each value cell is `text\value`, the text is kept.
pub fn read_trv2(text: &str) -> Result<TrvFile, TrvError> {
    let mut lines = text.lines();
    let header = lines.next().unwrap_or("").trim_start_matches('\u{feff}');
    if !header.starts_with(HEADER) {
        return Err(TrvError::Header);
    }
    let flag = |k: &str| header.split(',').find_map(|p| p.strip_prefix(k)).map(|v| v.eq_ignore_ascii_case("true"));
    let metric = flag("UnitIsMetric=").unwrap_or(true);
    let format = if flag("DirectionIsDecimalDms=").unwrap_or(true) { AngleFormat::DecimalDms } else { AngleFormat::Decimal };
    let mut rows = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let f = split_csv(line);
        let cell = |i: usize| f.get(i).map(|v| v.split('\\').next().unwrap_or("").replace('\t', ",")).unwrap_or_default();
        // Both arcs are "Arc" in the file: a radial direction makes it a
        // Radial Arc, else a Chord Arc (measured).
        let side = match cell(0).as_str() {
            "Arc" if !cell(1).trim().is_empty() => Side::ChordArc,
            "Arc" => Side::RadialArc,
            name => match Side::from_name(name) {
                Some(side) => side,
                None => continue,
            },
        };
        let has = |i: usize| !cell(i).trim().is_empty();
        let (delta, length) = match side {
            Side::RadialArc if has(6) && has(7) => (cell(7), String::new()),
            Side::ChordArc if has(2) && has(6) && has(7) => (String::new(), String::new()),
            _ => (cell(7), cell(8)),
        };
        rows.push(Row {
            side,
            angle: cell(1),
            distance: cell(2),
            occupied: cell(3),
            radial: if side == Side::RadialArc { cell(5) } else { String::new() },
            radius: cell(6),
            delta,
            length,
            name: f.get(9).cloned().unwrap_or_default(),
            description: f.get(10).cloned().unwrap_or_default(),
            chord: None,
        });
    }
    Ok(TrvFile { metric, format, rows })
}

/// A line split at commas outside double quotes ("" is a quote).
fn split_csv(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' if cur.is_empty() && !quoted => quoted = true,
            '"' if quoted => quoted = false,
            ',' if !quoted => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

fn csv(s: &str) -> String {
    if s.contains(',') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Writes the rows as a `.trv2` file: each value cell as `text\value`
/// (an angle's value is the direction the row leaves along, radians).
/// A number as a `.trv2` file writes it: the shortest text that reads back
/// the same value, in scientific form from 1E-05 down and from 1E+15 up
/// with a signed exponent of at least two digits (measured:
/// "2.4240684055376605E-05").
pub fn file_number(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return v.to_string();
    }
    let sci = format!("{v:e}");
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    if (-4..15).contains(&exp) {
        v.to_string()
    } else {
        format!("{mantissa}E{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs())
    }
}

pub fn write_trv2(file: &TrvFile, solved: &[Option<RowResult>]) -> String {
    let mut out = format!(
        "{HEADER},UnitIsMetric={},DirectionIsDecimalDms={}\r\n",
        if file.metric { "True" } else { "False" },
        if file.format == AngleFormat::DecimalDms { "True" } else { "False" }
    );
    for (k, row) in file.rows.iter().enumerate() {
        if row.is_blank() && row.side != Side::Point {
            continue;
        }
        let s = solved.get(k).and_then(|r| r.as_ref()).and_then(|r| r.as_ref().ok());
        let tv = |text: &str, value: Option<String>| -> String {
            if text.trim().is_empty() {
                String::new()
            } else {
                csv(&format!("{}\\{}", text.replace(',', "\t"), value.unwrap_or_default()))
            }
        };
        let num = |t: &str| number(t).map(file_number);
        // A bearing keeps its own value, 90° less its azimuth, unwrapped
        // (measured: N 1.5707963…, S -1.5707963…, N45E 0.785…).
        let bearing = |t: &str| parse_bearing(t, file.format).map(|d| (90.0 - azimuth(d)).to_radians());
        let angle_value = s.map(|s| match row.side {
            Side::Point => norm(s.direction + PI),
            _ => bearing(&row.angle).unwrap_or_else(|| norm(s.direction)),
        });
        let occupied_value = s.map(|s| format!("{}\t{}", file_number(s.end[0]), file_number(s.end[1])));
        let radial_value = s.and_then(|s| s.center.map(|c| bearing(&row.radial).unwrap_or_else(|| norm(dir(s.start, c)))));
        // An arc's worked-out Δ and length are written too (measured:
        // "47.124 / 47.124" for a length the row did not type).
        let arc = row.side.is_arc().then_some(s).flatten();
        let delta_text = match (row.delta.trim().is_empty(), arc) {
            (true, Some(s)) => dms_text(s.delta),
            _ => row.delta.clone(),
        };
        let length_text = match (row.length.trim().is_empty(), arc) {
            (true, Some(s)) => format!("{:.3}", s.length),
            _ => row.length.clone(),
        };
        let fields = [
            if row.side.is_arc() { "Arc".to_string() } else { row.side.name().to_string() },
            tv(&row.angle, angle_value.map(file_number)),
            tv(&row.distance, num(&row.distance)),
            tv(&row.occupied, occupied_value),
            String::new(),
            tv(&row.radial, radial_value.map(file_number)),
            tv(&row.radius, num(&row.radius)),
            tv(&delta_text, s.map(|s| file_number(s.delta.to_radians()))),
            tv(&length_text, s.map(|s| file_number(s.length)).or_else(|| num(&row.length))),
            csv(&row.name),
            csv(&row.description),
            String::new(),
        ];
        out.push_str(&fields.join(","));
        out.push_str("\r\n");
    }
    out
}

// ── Adjustment ──────────────────────────────────────────────────────────

/// An adjustment method of the Traverse Adjustment window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Method {
    Compass,
    Transit,
    Crandall,
    GrantLine,
}

impl Method {
    pub const ALL: [Method; 4] = [Method::Compass, Method::Transit, Method::Crandall, Method::GrantLine];

    pub fn name(self) -> &'static str {
        match self {
            Method::Compass => "Compass",
            Method::Transit => "Transit",
            Method::Crandall => "Crandall",
            Method::GrantLine => "Grant Line",
        }
    }

    /// The row colour the window and the applied lines use (measured).
    pub fn color(self) -> [u8; 3] {
        match self {
            Method::Compass => [192, 255, 255],
            Method::Transit => [255, 128, 128],
            Method::Crandall => [255, 255, 192],
            Method::GrantLine => [128, 255, 128],
        }
    }
}

/// The angular balance row colour (measured).
pub const ANGULAR_COLOR: [u8; 3] = [192, 192, 255];

/// How arcs take part in an adjustment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CurveMode {
    /// The arc is adjusted as its chord.
    #[default]
    AcrossChord,
    /// The arc is adjusted as its two tangents to the PI.
    AtPi,
}

/// One leg of a traverse as the adjustment sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Leg {
    /// The row it came from (1-based "Side" number), and its kind.
    pub side: usize,
    pub kind: Side,
    pub start: [f64; 2],
    pub end: [f64; 2],
    /// The point the leg ends at (its row's name).
    pub name: String,
    pub description: String,
    /// Arc legs: bulge from start to end.
    pub bulge: f64,
    /// An arc adjusted at its PI: 1 its first tangent, 2 its second, 3 its
    /// second extended along the line after it, 4 its first joined to the
    /// line before it (0 otherwise).
    pub part: u8,
}

impl Leg {
    pub fn length(&self) -> f64 {
        dist(self.start, self.end)
    }
    pub fn direction(&self) -> f64 {
        dir(self.start, self.end)
    }
}

/// The traverse's points and legs, from its solved rows. `points` are the
/// Point rows (1-based side, name, location).
pub struct Traverse {
    pub points: Vec<(usize, String, [f64; 2])>,
    /// The Point rows' descriptions, as `points`.
    pub descriptions: Vec<String>,
    pub legs: Vec<Leg>,
    /// The legs as drawn, arcs as arcs (each from its row, side shots too):
    /// the summary's arc figures.
    pub drawn: Vec<Leg>,
}

/// `extend` (adjusting at the PI): a line straight on into an arc's first
/// tangent, or from its second, joins it as one leg (measured: "Line-Arc1",
/// "Arc2-Line"; the arc's ends are then not leg ends, so the sides between
/// them adjust as the joined legs).
pub fn traverse(rows: &[Row], solved: &[Option<RowResult>], curves: CurveMode, extend: bool) -> Traverse {
    let mut points = Vec::new();
    let mut descriptions = Vec::new();
    let mut legs = Vec::new();
    let mut drawn = Vec::new();
    for (k, (row, r)) in rows.iter().zip(solved).enumerate() {
        let Some(Ok(s)) = r else { continue };
        let name = row.name.trim().to_string();
        match row.side {
            Side::Point => {
                points.push((k + 1, name, s.end));
                descriptions.push(row.description.clone());
            }
            kind => {
                drawn.push(Leg { side: k + 1, kind, start: s.start, end: s.end, name: name.clone(), description: String::new(), bulge: s.bulge, part: 0 });
                if curves == CurveMode::AtPi && kind.is_arc() {
                    if let Some(pi) = arc_pi(s) {
                        let joined = extend
                            && legs.last_mut().is_some_and(|last: &mut Leg| {
                                let on = last.part == 0 && last.kind == Side::Line && dist(last.end, s.start) < 1e-9 && straight(last.direction(), dir(s.start, pi));
                                if on {
                                    last.end = pi;
                                    last.name.clear();
                                    last.description.clear();
                                    last.part = 4;
                                }
                                on
                            });
                        if !joined {
                            legs.push(Leg { side: k + 1, kind: Side::Line, start: s.start, end: pi, name: String::new(), description: String::new(), bulge: 0.0, part: 1 });
                        }
                        legs.push(Leg { side: k + 1, kind: Side::Line, start: pi, end: s.end, name, description: row.description.clone(), bulge: 0.0, part: 2 });
                        continue;
                    }
                }
                if extend && kind == Side::Line {
                    if let Some(last) = legs.last_mut().filter(|l| l.part == 2 && dist(l.end, s.start) < 1e-9) {
                        if straight(last.direction(), dir(s.start, s.end)) {
                            last.end = s.end;
                            last.name = name;
                            last.description = row.description.clone();
                            last.part = 3;
                            continue;
                        }
                    }
                }
                legs.push(Leg { side: k + 1, kind, start: s.start, end: s.end, name, description: row.description.clone(), bulge: s.bulge, part: 0 });
            }
        }
    }
    Traverse { points, descriptions, legs, drawn }
}

/// Two directions (radians) the same way on.
fn straight(a: f64, b: f64) -> bool {
    ((b - a + PI).rem_euclid(2.0 * PI) - PI).abs() < 1e-9
}

/// A table row's side name (measured: "Arc1", "Arc2", "Arc2-Line" for an
/// arc adjusted at its PI).
pub fn leg_name(kind: Side, part: u8) -> String {
    match part {
        1 => "Arc1".into(),
        2 => "Arc2".into(),
        3 => "Arc2-Line".into(),
        4 => "Line-Arc1".into(),
        _ => tr(kind.name()),
    }
}

/// Where an arc's tangents at its ends meet.
fn arc_pi(s: &Solved) -> Option<[f64; 2]> {
    let half = 2.0 * s.bulge.atan();
    if half.abs() < 1e-12 || half.abs() >= PI / 2.0 - 1e-9 {
        return None;
    }
    let c = dist(s.start, s.end);
    // A positive bulge turns left, so the start tangent is right of the
    // chord by half the sweep.
    let d = dir(s.start, s.end) - half;
    Some(at(s.start, d, c / 2.0 / half.cos()))
}

/// What the window is asked for.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub start: String,
    pub end: String,
    /// A point name, or `X,Y`.
    pub closure: String,
    pub angular: bool,
    pub curves: CurveMode,
    /// The observed and closure directions (math, radians), read when the
    /// point of closure is a coordinate.
    pub directions: Option<(f64, f64)>,
}

/// One row of the closure summary.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub name: String,
    pub precision: f64,
    pub error: f64,
    /// Direction from the point of closure to where the traverse ends.
    pub error_direction: f64,
    /// Degrees.
    pub misclosure: f64,
    pub area: f64,
    pub perimeter: f64,
    /// The input with arcs (measured): its precision, area and perimeter
    /// along the arcs themselves, shown after the tangent or chord ones.
    pub arcs: Option<[f64; 3]>,
}

/// One row of the adjustment table: a leg as input or as a method left it.
#[derive(Debug, Clone, PartialEq)]
pub struct TableRow {
    /// `Some((number, kind))` on an input row, numbered in table order
    /// (measured: an arc adjusted at its PI counts as two sides).
    pub side: Option<(usize, Side)>,
    /// The leg's `part` (an arc's tangents at its PI).
    pub part: u8,
    pub method: String,
    pub occupied: Option<[f64; 2]>,
    pub end: [f64; 2],
    pub bearing: Option<String>,
    pub distance: Option<f64>,
    /// Method rows: change of the end, the direction (degrees) and the length.
    pub deltas: Option<([f64; 2], f64, f64)>,
}

/// One method's result: its legs (same order as the input legs) and summary.
#[derive(Debug, Clone, PartialEq)]
pub struct Adjusted {
    pub name: String,
    pub method: Option<Method>,
    pub legs: Vec<Leg>,
    pub summary: Summary,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AdjustError {
    StartInvalid,
    EndInvalid,
    ClosureInvalid,
    StartNotInTraverse,
    EndNotInTraverse,
    TooFewSides,
}

impl AdjustError {
    pub fn message(&self) -> &'static str {
        match self {
            AdjustError::StartInvalid => "Start point is invalid Point Number",
            AdjustError::EndInvalid => "End point is invalid Point Number",
            AdjustError::ClosureInvalid => "Point of closure is invalid",
            AdjustError::StartNotInTraverse => "Start point is not in the traverse",
            AdjustError::EndNotInTraverse => "End point is not in the traverse",
            AdjustError::TooFewSides => "Adjustment requires at least 3 sides",
        }
    }
}

/// The result of the window: the summaries and the adjusted legs of every
/// method (the angular balance first when asked).
#[derive(Debug, Clone, PartialEq)]
pub struct Adjustment {
    pub input: Adjusted,
    pub angular: Option<Adjusted>,
    pub methods: Vec<Adjusted>,
    /// Index range of the legs adjusted (the others ride along).
    pub range: std::ops::Range<usize>,
}

/// The index after the leg that ends at point `name`.
/// The traverse point a start or end field names: by its name, or by its
/// coordinates (the window shows a point the drawing does not have so).
fn named(t: &Traverse, text: &str) -> String {
    let Some(p) = parse_xy(text) else { return text.trim().to_string() };
    let near = |q: [f64; 2]| (q[0] - p[0]).hypot(q[1] - p[1]) < 1e-3;
    t.points
        .iter()
        .find(|q| near(q.2))
        .map(|q| q.1.clone())
        .or_else(|| t.legs.iter().rev().find(|l| l.kind != Side::SideShot && near(l.end)).map(|l| l.name.clone()))
        .unwrap_or_else(|| text.trim().to_string())
}

fn ends_at(t: &Traverse, name: &str) -> Option<usize> {
    t.legs.iter().position(|l| l.name.eq_ignore_ascii_case(name) && l.kind != Side::SideShot).map(|i| i + 1)
}

/// The point named `name` (a traverse point or leg end).
fn point_named(t: &Traverse, name: &str) -> Option<[f64; 2]> {
    t.points
        .iter()
        .find(|p| p.1.eq_ignore_ascii_case(name))
        .map(|p| p.2)
        .or_else(|| t.legs.iter().find(|l| l.name.eq_ignore_ascii_case(name)).map(|l| l.end))
}

/// Adjusts `t` between `req.start` and `req.end`, closing on `req.closure`,
/// with each of `methods`.
pub fn adjust(t: &Traverse, req: &Request, methods: &[Method]) -> Result<Adjustment, AdjustError> {
    let start_name = &named(t, &req.start);
    if start_name.is_empty() {
        return Err(AdjustError::StartInvalid);
    }
    let start_point = point_named(t, start_name).ok_or(AdjustError::StartNotInTraverse)?;
    let first = if t.points.iter().any(|p| p.1.eq_ignore_ascii_case(start_name)) {
        // The legs after the Point row named so.
        let side = t.points.iter().find(|p| p.1.eq_ignore_ascii_case(start_name)).map(|p| p.0).unwrap_or(0);
        t.legs.iter().position(|l| l.side > side).unwrap_or(t.legs.len())
    } else {
        ends_at(t, start_name).ok_or(AdjustError::StartNotInTraverse)?
    };
    if req.end.trim().is_empty() {
        return Err(AdjustError::EndInvalid);
    }
    let last = ends_at(t, &named(t, &req.end)).ok_or(AdjustError::EndNotInTraverse)?;
    if last <= first {
        return Err(AdjustError::EndNotInTraverse);
    }
    let closure = parse_xy(&req.closure).or_else(|| point_named(t, req.closure.trim())).ok_or(AdjustError::ClosureInvalid)?;
    let range = first..last;
    let sides = t.legs[range.clone()].iter().filter(|l| l.kind != Side::SideShot).count();
    // Measured: two sides adjust (a start, a station and an end point).
    if sides < 2 {
        return Err(AdjustError::TooFewSides);
    }
    let input = Adjusted {
        name: "Input".into(),
        method: None,
        legs: t.legs.clone(),
        // Measured: the input is measured as written too (a chord of
        // 14.1421 laid off as 14.142: 1 : 12,442, N 71°47'4" W).
        summary: summary("Input", &t.legs[range.clone()], start_point, closure),
    };
    let angular = req.angular.then(|| {
        let legs = angular_balance(&t.legs, range.clone(), start_point, closure);
        let summary = summary("Angular", &legs[range.clone()], start_point, closure);
        Adjusted { name: "Angular".into(), method: None, legs, summary }
    });
    let base = angular.as_ref().map_or(&t.legs, |a| &a.legs);
    let methods = methods
        .iter()
        .map(|m| {
            let legs = apply(*m, base, range.clone(), start_point, closure);
            let summary = summary(m.name(), &legs[range.clone()], start_point, closure);
            Adjusted { name: m.name().into(), method: Some(*m), legs, summary }
        })
        .collect();
    let mut a = Adjustment { input, angular, methods, range };
    a.input.summary.arcs = arc_figures(t, &a.input.legs[a.range.clone()], start_point, a.input.summary.error);
    // Closing on a coordinate (measured): every row's angular misclosure is
    // the closure direction less the observed one, and there is no area.
    // A coordinate at the start closes the loop as a point would (measured:
    // area and the closing side's misclosure, the directions shut).
    let elsewhere = parse_xy(&req.closure).filter(|c| dist(*c, start_point) > 1e-9);
    if let (Some(_), Some((observed, closing))) = (elsewhere, req.directions) {
        for r in std::iter::once(&mut a.input).chain(a.angular.iter_mut()).chain(a.methods.iter_mut()) {
            r.summary.misclosure = (closing - observed).to_degrees();
            r.summary.area = f64::NAN;
        }
    }
    Ok(a)
}

/// The legs inside `range` that are traverse sides, by index.
fn sides(legs: &[Leg], range: std::ops::Range<usize>) -> Vec<usize> {
    range.filter(|&i| legs[i].kind != Side::SideShot).collect()
}

/// Rebuilds `legs` after the sides were given new vectors (`vectors[i]`
/// for leg i): every leg leaves from where its station went; side shots and
/// the legs without a new vector keep their own vectors. A leg that does not
/// leave from the running station (after a new Point row) starts a new run
/// that has not moved.
fn rebuild(legs: &[Leg], vectors: &std::collections::HashMap<usize, [f64; 2]>) -> Vec<Leg> {
    let mut out = Vec::with_capacity(legs.len());
    let mut station = legs.first().map_or([0.0, 0.0], |l| l.start);
    let mut shift = [0.0, 0.0];
    for (i, l) in legs.iter().enumerate() {
        if dist(l.start, station) > 1e-9 {
            station = l.start;
            shift = [0.0, 0.0];
        }
        let v = vectors.get(&i).copied().unwrap_or(sub(l.end, l.start));
        let from = [l.start[0] + shift[0], l.start[1] + shift[1]];
        let to = [from[0] + v[0], from[1] + v[1]];
        if l.kind != Side::SideShot {
            station = l.end;
            shift = sub(to, l.end);
        }
        out.push(Leg { start: from, end: to, ..l.clone() });
    }
    out
}

/// Compass, Transit, Crandall or Grant Line on `legs` between the range's
/// ends, closing on `closure`.
fn apply(m: Method, legs: &[Leg], range: std::ops::Range<usize>, start: [f64; 2], closure: [f64; 2]) -> Vec<Leg> {
    let idx = sides(legs, range.clone());
    let v = |i: usize| sub(legs[i].end, legs[i].start);
    // Where the range ends now: the start plus every side.
    let end = idx.iter().fold(start, |p, &i| [p[0] + v(i)[0], p[1] + v(i)[1]]);
    let (ex, ey) = (end[0] - closure[0], end[1] - closure[1]);
    let mut vectors = std::collections::HashMap::new();
    match m {
        Method::Compass => {
            let total: f64 = idx.iter().map(|&i| legs[i].length()).sum();
            for &i in &idx {
                let w = if total > 0.0 { legs[i].length() / total } else { 0.0 };
                vectors.insert(i, [v(i)[0] - ex * w, v(i)[1] - ey * w]);
            }
        }
        Method::Transit => {
            let sx: f64 = idx.iter().map(|&i| v(i)[0].abs()).sum();
            let sy: f64 = idx.iter().map(|&i| v(i)[1].abs()).sum();
            for &i in &idx {
                let wx = if sx > 0.0 { v(i)[0].abs() / sx } else { 0.0 };
                let wy = if sy > 0.0 { v(i)[1].abs() / sy } else { 0.0 };
                vectors.insert(i, [v(i)[0] - ex * wx, v(i)[1] - ey * wy]);
            }
        }
        Method::Crandall => {
            // Directions held; lengths corrected by weighted least squares.
            let (mut a, mut b, mut c) = (0.0, 0.0, 0.0);
            for &i in &idx {
                let (dx, dy, d) = (v(i)[0], v(i)[1], legs[i].length().max(1e-12));
                a += dy * dy / d;
                b += dy * dx / d;
                c += dx * dx / d;
            }
            let det = a * c - b * b;
            let (ka, kb) = if det.abs() > 1e-18 { ((-ey * c + ex * b) / det, (-ex * a + ey * b) / det) } else { (0.0, 0.0) };
            for &i in &idx {
                let (dx, dy, d) = (v(i)[0], v(i)[1], legs[i].length().max(1e-12));
                let cl = ka * dy * dy / d + kb * dy * dx / d;
                let cd = ka * dy * dx / d + kb * dx * dx / d;
                vectors.insert(i, [dx + cd, dy + cl]);
            }
        }
        Method::GrantLine => {
            // Rotated and scaled so the range ends on the closure point.
            let (from, to) = (sub(end, start), sub(closure, start));
            let lf = from[0].hypot(from[1]);
            let k = if lf > 0.0 { to[0].hypot(to[1]) / lf } else { 0.0 };
            let rot = to[1].atan2(to[0]) - from[1].atan2(from[0]);
            for &i in &idx {
                let (x, y) = (v(i)[0] * k, v(i)[1] * k);
                vectors.insert(i, [x * rot.cos() - y * rot.sin(), x * rot.sin() + y * rot.cos()]);
            }
        }
    }
    let mut out = rebuild(legs, &vectors);
    // A method keeps an arc's bulge; Grant Line keeps its shape too.
    for (o, l) in out.iter_mut().zip(legs) {
        o.bulge = l.bulge;
    }
    out
}

/// The angular balance: the misclosure shared out equally over the sides'
/// angles; the last side then aims at the point of closure (measured).
fn angular_balance(legs: &[Leg], range: std::ops::Range<usize>, start: [f64; 2], closure: [f64; 2]) -> Vec<Leg> {
    let idx = sides(legs, range);
    let n = idx.len();
    let mis = misclosure(legs, &idx, closure).to_radians();
    let step = if n > 0 { mis / n as f64 } else { 0.0 };
    let mut vectors = std::collections::HashMap::new();
    let mut p = start;
    for (k, &i) in idx.iter().enumerate() {
        let len = legs[i].length();
        let d = if k + 1 < n { legs[i].direction() + step * (k + 1) as f64 } else { dir(p, closure) };
        let v = [len * d.cos(), len * d.sin()];
        p = [p[0] + v[0], p[1] + v[1]];
        vectors.insert(i, v);
    }
    rebuild(legs, &vectors)
}

/// The direction from the last side's start to the point of closure less
/// the last side's direction, both in [0, 360) (degrees; not normalized,
/// measured).
fn misclosure(legs: &[Leg], idx: &[usize], closure: [f64; 2]) -> f64 {
    let Some(&l) = idx.last() else { return 0.0 };
    let a = norm(dir(legs[l].start, closure)).to_degrees();
    let b = norm(legs[l].direction()).to_degrees();
    a - b
}

/// The closure summary of a run of legs, measured as the window shows the
/// sides: bearings to whole seconds and lengths to three places, laid off
/// from the start again (measured: this is where an adjusted traverse's
/// small remaining error comes from, and an input chord's).
fn summary(name: &str, legs: &[Leg], start: [f64; 2], closure: [f64; 2]) -> Summary {
    let sides: Vec<&Leg> = legs.iter().filter(|l| l.kind != Side::SideShot).collect();
    let mut p = start;
    let mut perimeter = 0.0;
    for l in &sides {
        let az = (azimuth(l.direction()) * 3600.0).round() / 3600.0;
        p = at(p, norm((90.0 - az).to_radians()), (l.length() * 1000.0).round() / 1000.0);
        // Measured: the perimeter is the sides' own lengths (an adjusted
        // run's lengths to millimetres summed 400.061 where it shows 400.060).
        perimeter += l.length();
    }
    let e = sub(p, closure);
    let error = e[0].hypot(e[1]);
    // Precision and error come from the sides as written (bearings to whole
    // seconds, lengths to millimetres); the misclosure and the area from
    // the coordinates themselves (measured: Compass -0.0000 (d) and
    // 10001.00 sq.m where the written sides leave 0.001 m).
    let actual: Vec<Leg> = sides.iter().map(|l| (*l).clone()).collect();
    let idx: Vec<usize> = (0..actual.len()).collect();
    let misclosure = misclosure(&actual, &idx, closure);
    let mut poly = vec![start];
    poly.extend(actual.iter().map(|l| l.end));
    let mut a = 0.0;
    for i in 0..poly.len() {
        let (u, w) = (poly[i], poly[(i + 1) % poly.len()]);
        a += u[0] * w[1] - w[0] * u[1];
    }
    Summary {
        name: name.into(),
        precision: perimeter / error,
        error,
        error_direction: e[1].atan2(e[0]),
        misclosure,
        area: (a / 2.0).abs(),
        perimeter,
        arcs: None,
    }
}

/// The precision, area and perimeter of the sides `legs` follow, along
/// their rows' arcs (measured: the precision is that perimeter over the
/// error to millimetres); `None` without an arc among them.
fn arc_figures(t: &Traverse, legs: &[Leg], start: [f64; 2], error: f64) -> Option<[f64; 3]> {
    let lo = legs.iter().map(|l| l.side).min()?;
    let hi = legs.iter().map(|l| l.side).max()?;
    let run: Vec<&Leg> = t.drawn.iter().filter(|l| (lo..=hi).contains(&l.side) && l.kind != Side::SideShot).collect();
    if !run.iter().any(|l| l.kind.is_arc() && l.bulge != 0.0) {
        return None;
    }
    let (mut area, mut perimeter, mut p) = (0.0, 0.0, start);
    for l in &run {
        let (c, sweep) = (l.length(), 4.0 * l.bulge.atan());
        area += p[0] * l.end[1] - l.end[0] * p[1];
        if l.bulge == 0.0 {
            perimeter += c;
        } else {
            let r = c / (2.0 * (sweep / 2.0).sin().abs());
            perimeter += r * sweep.abs();
            // The segment between chord and arc, on the side it bulges.
            area += sweep.signum() * r * r * (sweep.abs() - sweep.abs().sin());
        }
        p = l.end;
    }
    area += p[0] * start[1] - start[0] * p[1];
    let rounded = (error * 1000.0).round() / 1000.0;
    Some([perimeter / rounded, (area / 2.0).abs(), perimeter])
}

impl Adjustment {
    /// Every result, as the summary lists them: input, angular, methods.
    pub fn all(&self) -> impl Iterator<Item = &Adjusted> {
        std::iter::once(&self.input).chain(self.angular.iter()).chain(self.methods.iter())
    }

    /// The adjustment table: each Point row and each leg's input row,
    /// in side order, a row per result after each leg.
    pub fn table(&self, points: &[(usize, String, [f64; 2])]) -> Vec<TableRow> {
        let mut rows = Vec::new();
        let base = self.angular.as_ref().unwrap_or(&self.input);
        let mut items: Vec<(usize, Option<usize>)> = points.iter().map(|p| (p.0, None)).collect();
        items.extend(self.input.legs.iter().enumerate().map(|(i, l)| (l.side, Some(i))));
        items.sort_by_key(|(side, leg)| (*side, leg.is_some()));
        let mut seq = 0;
        for (side, leg) in items {
            let Some(i) = leg else {
                if let Some(p) = points.iter().find(|p| p.0 == side) {
                    seq += 1;
                    rows.push(TableRow { side: Some((seq, Side::Point)), part: 0, method: "Input".into(), occupied: None, end: p.2, bearing: None, distance: None, deltas: None });
                }
                continue;
            };
            let l = &self.input.legs[i];
            seq += 1;
            rows.push(TableRow {
                side: Some((seq, l.kind)),
                part: l.part,
                method: "Input".into(),
                occupied: Some(l.start),
                end: l.end,
                bearing: Some(bearing_text(l.direction())),
                distance: Some(l.length()),
                deltas: None,
            });
            let inside = self.range.contains(&i) && l.kind != Side::SideShot;
            for a in self.angular.iter().chain(self.methods.iter()) {
                let m = &a.legs[i];
                let b = if a.method.is_some() { &base.legs[i] } else { l };
                let deltas = if inside {
                    let mut da = (m.direction() - b.direction()).to_degrees();
                    if m.length() < 1e-12 {
                        // A leg of no length points south (measured).
                        da = -90.0 - b.direction().to_degrees();
                    }
                    let da = (da + 180.0).rem_euclid(360.0) - 180.0;
                    (sub(m.end, b.end), da, m.length() - b.length())
                } else {
                    (sub(m.end, m.start), 0.0, 0.0)
                };
                rows.push(TableRow {
                    side: None,
                    part: 0,
                    method: a.name.clone(),
                    occupied: Some(m.start),
                    end: m.end,
                    bearing: Some(if m.length() < 1e-12 { "S".into() } else { bearing_text(m.direction()) }),
                    distance: Some(m.length()),
                    deltas: Some(deltas),
                });
            }
        }
        rows
    }
}

/// `1 : 31,884`; `NaN` when nothing closes, `Infinity` with no error.
pub fn precision_text(p: f64) -> String {
    if p.is_nan() {
        return "1 : NaN".into();
    }
    if p.is_infinite() {
        return "1 : Infinity".into();
    }
    let n = p.round() as u64;
    let digits = n.to_string();
    let mut grouped = String::new();
    for (k, c) in digits.chars().enumerate() {
        if k > 0 && (digits.len() - k).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("1 : {grouped}")
}

/// The unit marks of a drawing: length and area.
pub fn units(metric: bool) -> (&'static str, &'static str) {
    if metric { ("m", "sq.m") } else { ("'", "sq.ft") }
}

/// Writes the adjusted traverse of `a` as a `.trv2` file (Point rows with
/// the adjusted bearings and lengths; side shots kept as such).
/// The direction of a bearing as written (whole seconds), as the file's
/// radian value is read back from it (measured: `N 0°0'14" E` stores
/// 1.5707284528795413).
fn rounded_direction(direction: f64) -> f64 {
    let seconds = (azimuth(direction) * 3600.0).round();
    norm((90.0 - seconds / 3600.0).to_radians())
}

pub fn adjusted_trv2(a: &Adjusted, points: &[(usize, String, [f64; 2])], descriptions: &[String], metric: bool) -> String {
    let mut out = format!("{HEADER},UnitIsMetric={},DirectionIsDecimalDms=False\r\n", if metric { "True" } else { "False" });
    let first_side = a.legs.first().map_or(usize::MAX, |l| l.side);
    let xy = |p: [f64; 2]| format!("{:.4}\t{:.4}\\{}\t{}", p[0], p[1], file_number(p[0]), file_number(p[1]));
    for (k, p) in points.iter().enumerate().filter(|(_, p)| p.0 < first_side) {
        let desc = descriptions.get(k).map_or("", |d| d.as_str());
        out.push_str(&format!("Point,,,{},,,,,,{},{},\r\n", xy(p.2), csv(&p.1), csv(desc)));
    }
    for l in &a.legs {
        let side = if l.kind == Side::SideShot { "Side Shot" } else { "Point" };
        out.push_str(&format!(
            "{side},{}\\{},{:.3}\\{},{},,,,,,{},{},\r\n",
            csv(&bearing_text(l.direction())),
            file_number(rounded_direction(l.direction())),
            l.length(),
            file_number((l.length() * 1000.0).round() / 1000.0),
            xy(l.end),
            csv(&l.name),
            csv(&l.description)
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_numbers() {
        assert_eq!(file_number(2.4240684055376605e-5), "2.4240684055376605E-05");
        assert_eq!(file_number(0.0001), "0.0001");
        assert_eq!(file_number(1e15), "1E+15");
        assert_eq!(file_number(123456789012345.0), "123456789012345");
        assert_eq!(file_number(-1.5e-7), "-1.5E-07");
        assert_eq!(file_number(1000.0), "1000");
    }

    #[test]
    fn chord_arc_from_radius_and_length() {
        let rows = vec![
            Row { side: Side::Point, occupied: "0,0".into(), angle: "0".into(), ..Default::default() },
            Row { side: Side::ChordArc, angle: "90".into(), radius: "15".into(), length: "21.892".into(), ..Default::default() },
        ];
        let solved = solve(&rows, AngleFormat::DecimalDms, &|_| None);
        let Some(Some(Ok(s))) = solved.get(1) else { panic!() };
        assert!((s.chord - 20.0).abs() < 1e-12);
        assert!((s.delta.abs() - 83.62062979155719).abs() < 1e-9);
    }

    fn closed() -> Vec<Row> {
        let row = |side: Side, angle: &str, distance: &str, name: &str| Row { side, angle: angle.into(), distance: distance.into(), name: name.into(), ..Default::default() };
        vec![
            Row { occupied: "1000,1000".into(), ..row(Side::Point, "90", "", "1") },
            row(Side::Line, "90", "100.02", "2"),
            row(Side::Line, "90.001", "99.98", "3"),
            row(Side::Line, "89.595", "100.03", "4"),
            row(Side::Line, "90.0005", "99.99", "5"),
            row(Side::SideShot, "45", "20", "6"),
            row(Side::Line, "90", "10", "7"),
        ]
    }

    /// The closed traverse measured in the reference: input 1:31,884 /
    /// 0.013 m, Compass 1:336,237, Transit and Crandall 1:944,101, Grant
    /// Line NaN; with the angular balance 1:28,814, Compass 1:353,283.
    #[test]
    fn closure_matches_the_reference() {
        let rows = closed();
        let solved = solve(&rows, AngleFormat::DecimalDms, &|_| None);
        let t = traverse(&rows, &solved, CurveMode::AcrossChord, true);
        let req = Request { start: "1".into(), end: "5".into(), closure: "1".into(), angular: false, curves: CurveMode::AcrossChord, directions: None };
        let a = adjust(&t, &req, &Method::ALL).unwrap();
        assert_eq!(precision_text(a.input.summary.precision), "1 : 31,884");
        assert_eq!(format!("{:.3}", a.input.summary.error), "0.013");
        assert_eq!(bearing_text(a.input.summary.error_direction), "S 37°8'59\" W");
        assert_eq!(format!("{:.4}", a.input.summary.misclosure), "0.0043");
        assert_eq!(format!("{:.2}", a.input.summary.area), "10000.88");
        assert_eq!(precision_text(a.methods[0].summary.precision), "1 : 336,237");
        assert_eq!(precision_text(a.methods[1].summary.precision), "1 : 944,101");
        assert_eq!(precision_text(a.methods[2].summary.precision), "1 : 944,101");
        assert_eq!(precision_text(a.methods[3].summary.precision), "1 : NaN");
        let req = Request { angular: true, ..req };
        let a = adjust(&t, &req, &Method::ALL).unwrap();
        assert_eq!(precision_text(a.angular.as_ref().unwrap().summary.precision), "1 : 28,814");
        assert_eq!(precision_text(a.methods[0].summary.precision), "1 : 353,283");
        assert_eq!(precision_text(a.methods[1].summary.precision), "1 : 1,219,139");
    }

    /// Measured: a line straight into a radial arc's first tangent and one
    /// straight on from its second join them at the PI.
    #[test]
    fn tangents_extend_to_the_pi() {
        let text = r#"TrvFileHeader,Version=2,UnitIsMetric=True,DirectionIsDecimalDms=True
Point,,,1000	1000\1000	1000,,,,,,101,,
Line,E\0,90\90,,,,,,,102,,
Arc,,,,,N\1.5707963267948966,10\10,-90\-1.5707963267948966,15.708\15.707963267948966,103,,
Line,N\1.5707963267948966,90.02\90.02,,,,,,,104,,
"#;
        let f = read_trv2(text).unwrap();
        let solved = solve(&f.rows, f.format, &|_| None);
        let t = traverse(&f.rows, &solved, CurveMode::AtPi, true);
        let names: Vec<String> = t.legs.iter().map(|l| leg_name(l.kind, l.part)).collect();
        assert_eq!(names, ["Line-Arc1", "Arc2-Line"]);
        assert!(dist(t.legs[0].end, [1100.0, 1000.0]) < 1e-9);
        assert!(dist(t.legs[1].end, [1100.0, 1100.02]) < 1e-9);
        assert_eq!(traverse(&f.rows, &solved, CurveMode::AtPi, false).legs.len(), 4);
    }

    /// Measured: a loop closing on its start's coordinates has an area and
    /// a misclosure; with an arc the input also shows its arc figures.
    #[test]
    fn closing_on_the_start_coordinates() {
        let text = r#"TrvFileHeader,Version=2,UnitIsMetric=True,DirectionIsDecimalDms=True
Point,,,1000	1000\1000	1000,,,,,,101,,
Line,E\0,90\90,,,,,,,102,,
Arc,,,,,N\1.5707963267948966,10\10,-90\-1.5707963267948966,15.708\15.707963267948966,103,,
Line,N\1.5707963267948966,90.02\90.02,,,,,,,104,,
Line,W\3.141592653589793,100.03\100.03,,,,,,,105,,
Line,S\-1.5707963267948966,100.01\100.01,,,,,,,106,,
"#;
        let f = read_trv2(text).unwrap();
        let solved = solve(&f.rows, f.format, &|_| None);
        let t = traverse(&f.rows, &solved, CurveMode::AtPi, true);
        let req = Request { start: "101".into(), end: "106".into(), closure: "1000,1000".into(), angular: false, curves: CurveMode::AtPi, directions: Some((0.0, 0.0)) };
        let a = adjust(&t, &req, &Method::ALL).unwrap();
        let [p, _, _, m, area, per] = summary_texts(&a.input.summary, true);
        assert_eq!(p, "1 : 12,651 | 12367.7489");
        assert_eq!(m, "0.0172 (d)");
        assert_eq!(area, "10005.00sq.m | 9983.54sq.m");
        assert_eq!(per, "400.060m | 395.768m");
        assert_eq!(precision_text(a.methods[0].summary.precision), "1 : 837,169");
        let t = traverse(&f.rows, &solved, CurveMode::AtPi, false);
        let a = adjust(&t, &req, &Method::ALL).unwrap();
        assert_eq!(precision_text(a.methods[0].summary.precision), "1 : 705,359");
        assert_eq!(format!("{:.3}", a.methods[1].summary.perimeter), "400.060");
    }

    #[test]
    fn angles_and_bearings_read() {
        assert!((parse_angle("89.595", AngleFormat::DecimalDms).unwrap() - (89.0 + 59.0 / 60.0 + 50.0 / 3600.0)).abs() < 1e-12);
        assert!((parse_angle("45.3", AngleFormat::DecimalDms).unwrap() - 45.5).abs() < 1e-12);
        assert!((parse_bearing("N45E", AngleFormat::DecimalDms).unwrap() - PI / 4.0).abs() < 1e-12);
        assert_eq!(bearing_label(-PI * 0.75), "S 45°00'00\" W");
    }
}

// ── Report ──────────────────────────────────────────────────────────────

/// What a report shows besides the results.
#[derive(Debug, Clone, PartialEq)]
pub struct ReportInfo {
    pub file: String,
    pub applied: Method,
    pub start: String,
    pub end: String,
    pub closure: String,
    pub angular: bool,
    pub backsight: String,
    pub closure_direction: String,
    pub metric: bool,
    /// Every displayed method, or only the one to apply.
    pub all: bool,
}

pub fn summary_texts(s: &Summary, metric: bool) -> [String; 6] {
    let (u, ar) = units(metric);
    let mut texts = [
        precision_text(s.precision),
        format!("{:.3}{u}", s.error),
        if s.error > 0.0 { bearing_text(s.error_direction) } else { "S".into() },
        format!("{:.4} (d)", s.misclosure),
        area_text(s.area, ar),
        format!("{:.3}{u}", s.perimeter),
    ];
    // Measured: "1 : 12,651 | 12367.7489", "10005.00sq.m | 9983.54sq.m"
    // (no area: "N/A" alone), "400.060m | 395.768m".
    if let Some([p, a, per]) = s.arcs {
        texts[0] = format!("{} | {p:.4}", texts[0]);
        if !s.area.is_nan() {
            texts[4] = format!("{} | {}", texts[4], area_text(a, ar));
        }
        texts[5] = format!("{} | {per:.3}{u}", texts[5]);
    }
    texts
}

/// An area, "N/A" when there is none (closing on a coordinate).
pub fn area_text(area: f64, unit: &str) -> String {
    if area.is_nan() { "N/A".into() } else { format!("{area:.2}{unit}") }
}


fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The report's words in the user's language.
fn tr(s: &str) -> String {
    crate::t!(s).into_owned()
}

/// The report's sub-title: the file, where the traverse starts, ends and
/// closes, and the angular balance.
fn report_route(info: &ReportInfo) -> String {
    let mut s = format!(
        "{} · {} {} → {} {} → {} {} · ",
        info.file,
        tr("Start"),
        info.start,
        tr("End"),
        info.end,
        tr("Closure"),
        info.closure
    );
    if info.angular {
        s.push_str(&crate::tf!("Angular balance on (backsight {}, closure direction {})", info.backsight, info.closure_direction));
    } else {
        s.push_str(&tr("Angular balance off"));
    }
    s
}

/// The rows of the sides table for the results named `names`: the side
/// shown on the first row of each side kept. Measured columns: occupied
/// point, ending point ("E,N" with the unit), northing, easting, bearing,
/// distance, ΔX, ΔY, ΔAngle (decimal degrees) and ΔDistance.
fn report_side_rows(a: &Adjustment, points: &[(usize, String, [f64; 2])], names: &[&str], metric: bool) -> Vec<(String, String, [String; 10])> {
    let (u, _) = units(metric);
    let xy = |p: [f64; 2]| format!("{:.4}{u},{:.4}{u}", p[0], p[1]);
    let mut out = Vec::new();
    let mut label = String::new();
    for row in a.table(points) {
        if let Some((n, k)) = row.side {
            label = format!("{n} {}", leg_name(k, row.part));
        }
        if !names.contains(&row.method.as_str()) {
            continue;
        }
        // A change that rounds to nothing is written unsigned (measured: "0.0000m").
        let unsigned = |t: String| if t.starts_with('-') && !t.bytes().any(|b| (b'1'..=b'9').contains(&b)) { t[1..].to_string() } else { t };
        let [dx, dy, da, dd] = row.deltas.map_or_else(Default::default, |(d, an, l)| {
            [format!("{:.4}{u}", d[0]), format!("{:.4}{u}", d[1]), format!("{an:.4} (d)"), format!("{l:.3}{u}")].map(unsigned)
        });
        out.push((
            std::mem::take(&mut label),
            row.method.clone(),
            [
                row.occupied.map(xy).unwrap_or_default(),
                xy(row.end),
                format!("{:.4}{u}", row.end[1]),
                format!("{:.4}{u}", row.end[0]),
                row.bearing.clone().unwrap_or_default(),
                row.distance.map(|d| format!("{d:.3}{u}")).unwrap_or_default(),
                dx,
                dy,
                da,
                dd,
            ],
        ));
    }
    out
}

/// The adjusted traverse drawn as SVG: the applied method's legs and its
/// points numbered.
fn report_svg(r: &Adjusted, c: [u8; 3]) -> String {
    let all: Vec<[f64; 2]> = r.legs.iter().flat_map(|l| [l.start, l.end]).collect();
    if all.is_empty() {
        return String::new();
    }
    let (mut lo, mut hi) = (all[0], all[0]);
    for p in &all {
        lo = [lo[0].min(p[0]), lo[1].min(p[1])];
        hi = [hi[0].max(p[0]), hi[1].max(p[1])];
    }
    let (w, h) = (280.0_f64, 280.0_f64);
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-9);
    let k = (w - 40.0) / span;
    let (ox, oy) = ((w - (hi[0] - lo[0]) * k) / 2.0, (h - (hi[1] - lo[1]) * k) / 2.0);
    let map = |p: [f64; 2]| (ox + (p[0] - lo[0]) * k, h - oy - (p[1] - lo[1]) * k);
    let mut out = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">");
    for l in &r.legs {
        let (x1, y1) = map(l.start);
        let (x2, y2) = map(l.end);
        out.push_str(&format!("<line x1=\"{x1:.1}\" y1=\"{y1:.1}\" x2=\"{x2:.1}\" y2=\"{y2:.1}\" stroke=\"rgb({},{},{})\" stroke-width=\"2\"/>", c[0], c[1], c[2]));
    }
    for l in &r.legs {
        let (x, y) = map(l.end);
        out.push_str(&format!(
            "<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"3.5\" fill=\"rgb({},{},{})\"/><text x=\"{:.1}\" y=\"{:.1}\" font-size=\"11\" fill=\"#333\">{}</text>",
            c[0],
            c[1],
            c[2],
            x + 6.0,
            y - 6.0,
            esc(&l.name)
        ));
    }
    out.push_str("</svg>");
    out
}

/// A colour for the report's dots: a method's own, deepened so it reads on
/// white (the window's colours are pale).
fn ink(c: [u8; 3]) -> String {
    let k = |v: u8| (f32::from(v) * 0.75) as u8;
    format!("rgb({},{},{})", k(c[0]), k(c[1]), k(c[2]))
}

/// The report as an HTML page: a heading, the figures of the applied
/// method, the adjusted traverse, the methods side by side and the sides
/// of the input and the applied method; with every method shown, the
/// other methods' sides follow on a new page (Appendix A).
pub fn report_html(a: &Adjustment, points: &[(usize, String, [f64; 2])], info: &ReportInfo, color: &dyn Fn(&Adjusted) -> [u8; 3]) -> String {
    let title = tr("Traverse Adjustment Report");
    let applied = a.methods.iter().find(|r| r.method == Some(info.applied)).unwrap_or(&a.input);
    let mut h = format!("<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"/><title>{}</title><style>\n", esc(&title));
    h.push_str("body{font-family:Segoe UI,Arial,sans-serif;font-size:12px;color:#1d2228;margin:24px;background:#fff}h1{font-size:20px;margin:0}h2{font-size:13px;margin:0 0 8px}\n.head{display:flex;justify-content:space-between;align-items:flex-end;border-bottom:2px solid #1ba1e2;padding-bottom:8px;margin-bottom:14px}.sub{color:#5b6570;font-size:11.5px;margin-top:2px}.who{color:#5b6570;font-size:11px;text-align:right}\n.kpis{display:flex;gap:10px;margin-bottom:14px}.kpi{flex:1;border:1px solid #dde2e7;border-radius:6px;padding:8px 12px}.kpi .l{color:#5b6570;font-size:11px}.kpi .v{font-size:19px;margin-top:4px}.kpi .g{color:#2e9e4f;font-size:10.5px;margin-left:4px}\n.body{display:flex;gap:14px}.card{border:1px solid #dde2e7;border-radius:6px;padding:10px}.left{flex:0 0 300px}.right{flex:1}\ntable{border-collapse:collapse;width:100%;margin-bottom:16px}td,th{padding:4px 6px;white-space:nowrap;border-bottom:1px solid #e3e7ec;text-align:left}th{font-weight:500;color:#5b6570;border-bottom:1px solid #1d2228}td.n,th.n{text-align:right}tr.on td{background:#e8f4fb;font-weight:600}\n.dot{display:inline-block;width:8px;height:8px;border-radius:4px;margin-right:6px;vertical-align:middle}.note{border:1px dashed #b8c0c8;border-radius:6px;padding:8px 12px;color:#5b6570;margin-top:6px}.page{page-break-before:always;break-before:page;margin-top:24px}\n</style></head><body>\n");
    h.push_str(&format!(
        "<div class=\"head\"><div><h1>{}</h1><div class=\"sub\">{}</div></div><div class=\"who\">{}<br/>{}</div></div>\n",
        esc(&title),
        esc(&report_route(info)),
        esc(&crate::tf!("Client: {}", "Client, Client Company, Address 1")),
        esc(&crate::tf!("Prepared by: {}", "Preparer, Your Company Name, 123 Main Street"))
    ));
    let [ap, ae, _, _, aa, aper] = summary_texts(&applied.summary, info.metric);
    let [ip, ie, ..] = summary_texts(&a.input.summary, info.metric);
    let better = applied.summary.precision > a.input.summary.precision;
    let kpi = |l: &str, v: &str, g: Option<String>| format!("<div class=\"kpi\"><div class=\"l\">{}</div><div class=\"v\">{}{}</div></div>", esc(l), esc(v), g.map(|g| format!("<span class=\"g\">{}</span>", esc(&g))).unwrap_or_default());
    h.push_str("<div class=\"kpis\">");
    h.push_str(&kpi(&tr("Applied method"), &tr(info.applied.name()), None));
    h.push_str(&kpi(&tr("Precision"), &ap, Some(format!("{}{}", if better { "▲ " } else { "" }, crate::tf!("input {}", ip)))));
    h.push_str(&kpi(&tr("Error Distance"), &ae, Some(crate::tf!("input {}", ie).into_owned())));
    h.push_str(&kpi(&tr("Area"), &aa, None));
    h.push_str(&kpi(&tr("Perimeter"), &aper, None));
    h.push_str("</div>\n<div class=\"body\"><div class=\"card left\">");
    h.push_str(&format!("<h2>{}</h2>{}</div><div class=\"right\">", esc(&tr("Adjusted traverse")), report_svg(applied, [27, 161, 226])));
    h.push_str(&format!("<h2>{}</h2><table><tr>", esc(&tr("Method comparison"))));
    for (c, n) in [("Method", false), ("Precision", true), ("Error", true), ("Error Direction", false), ("Angular", true), ("Area", true), ("Perimeter", true)] {
        h.push_str(&format!("<th{}>{}</th>", if n { " class=\"n\"" } else { "" }, esc(&tr(c))));
    }
    h.push_str("</tr>\n");
    for r in a.all() {
        let on = r.method == Some(info.applied) || r.name == "Angular";
        let c = if r.name == "Input" { [150, 150, 150] } else { color(r) };
        let [p, e, d, m, ar, per] = summary_texts(&r.summary, info.metric);
        h.push_str(&format!(
            "<tr{}><td><span class=\"dot\" style=\"background:{}\"></span>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>\n",
            if on { " class=\"on\"" } else { "" },
            ink(c),
            esc(&tr(&r.name)),
            esc(&p),
            esc(&e),
            esc(&d),
            esc(&m),
            esc(&ar),
            esc(&per)
        ));
    }
    h.push_str("</table>\n");
    let sides_table = |h: &mut String, names: &[&str]| {
        h.push_str("<table><tr>");
        for (c, n) in [("Side", false), ("Method", false), ("Occupied Point", false), ("Ending Point", false), ("Northing", true), ("Easting", true), ("Bearing", false), ("Distance", true), ("ΔX", true), ("ΔY", true), ("ΔAngle", true), ("ΔDistance", true)] {
            h.push_str(&format!("<th{}>{}</th>", if n { " class=\"n\"" } else { "" }, esc(&tr(c))));
        }
        h.push_str("</tr>\n");
        for (side, method, v) in report_side_rows(a, points, names, info.metric) {
            let c = a.all().find(|r| r.name == method).map_or([150, 150, 150], |r| if r.name == "Input" { [150, 150, 150] } else { color(r) });
            h.push_str(&format!("<tr><td>{}</td><td><span class=\"dot\" style=\"background:{}\"></span>{}</td>", esc(&side), ink(c), esc(&tr(&method))));
            for (k, x) in v.iter().enumerate() {
                let n = !matches!(k, 0 | 1 | 4);
                h.push_str(&format!("<td{}>{}</td>", if n { " class=\"n\"" } else { "" }, esc(x)));
            }
            h.push_str("</tr>\n");
        }
        h.push_str("</table>\n");
    };
    // Twelve columns: the sides table runs full width under the cards.
    h.push_str("</div></div>\n");
    h.push_str(&format!("<h2>{}</h2>", esc(&crate::tf!("Sides — Input and {}", tr(info.applied.name())))));
    sides_table(&mut h, &["Input", info.applied.name()]);
    let others: Vec<&Adjusted> = a.all().filter(|r| r.name != "Input" && r.method != Some(info.applied)).collect();
    if info.all && !others.is_empty() {
        let list = others.iter().map(|r| tr(&r.name)).collect::<Vec<_>>().join(", ");
        h.push_str(&format!("<div class=\"note\">{}</div>\n", esc(&crate::tf!("Appendix A — Side statistics of the other methods ({}) on the next page.", list))));
        h.push_str(&format!("<div class=\"page\"><h2>{}</h2>", esc(&tr("Appendix A — Other methods"))));
        let names: Vec<&str> = others.iter().map(|r| r.name.as_str()).collect();
        sides_table(&mut h, &names);
        h.push_str("</div>\n");
    }
    h.push_str("</body></html>\n");
    h
}

/// The pages of a PDF being written: those finished and the open one.
#[derive(Default)]
struct Pages {
    done: Vec<Vec<printpdf::Op>>,
    ops: Vec<printpdf::Op>,
}

impl Pages {
    /// Finishes the open page and begins the next.
    fn turn(&mut self) {
        self.done.push(std::mem::take(&mut self.ops));
    }
}

/// The report as a PDF (A4 landscape pages), laid out as the HTML page:
/// heading, figures, method comparison, sides; Appendix A on a new page.
pub fn report_pdf(a: &Adjustment, points: &[(usize, String, [f64; 2])], info: &ReportInfo) -> Vec<u8> {
    use printpdf::*;
    let (pw, ph) = (297.0_f32, 210.0_f32);
    let mut pages = Pages::default();
    let mut y = ph - 16.0;
    let font = PdfFontHandle::Builtin(BuiltinFont::Helvetica);
    let bold = PdfFontHandle::Builtin(BuiltinFont::HelveticaBold);
    // ponytail: the built-in Helvetica has only Latin-1; letters outside it
    // are written in their nearest ASCII form (embed a TrueType face to keep them).
    let clean = |s: &str| -> String {
        s.chars()
            .map(|c| match c {
                'Δ' => 'd',
                'ğ' => 'g',
                'Ğ' => 'G',
                'ş' => 's',
                'Ş' => 'S',
                'ı' => 'i',
                'İ' => 'I',
                '→' => '>',
                '—' => '-',
                '·' => '|',
                '▲' => '+',
                c => c,
            })
            .collect()
    };
    let put = |pages: &mut Pages, y: f32, x: f32, size: f32, b: bool, s: &str| {
        let ops = &mut pages.ops;
        ops.push(Op::StartTextSection);
        ops.push(Op::SetFont { font: if b { bold.clone() } else { font.clone() }, size: Pt(size) });
        ops.push(Op::SetTextCursor { pos: Point { x: Mm(x).into(), y: Mm(y).into() } });
        ops.push(Op::ShowText { items: vec![TextItem::Text(clean(s))] });
        ops.push(Op::EndTextSection);
    };
    let line = |pages: &mut Pages, y: &mut f32, step: f32| {
        *y -= step;
        if *y < 14.0 {
            pages.turn();
            *y = ph - 16.0;
        }
    };
    let rule = |pages: &mut Pages, y: f32, c: (f32, f32, f32), w: f32| {
        let ops = &mut pages.ops;
        ops.push(Op::SetOutlineColor { col: printpdf::Color::Rgb(Rgb { r: c.0, g: c.1, b: c.2, icc_profile: None }) });
        ops.push(Op::SetOutlineThickness { pt: Pt(w) });
        ops.push(Op::DrawLine {
            line: Line { points: vec![LinePoint { p: Point { x: Mm(14.0).into(), y: Mm(y).into() }, bezier: false }, LinePoint { p: Point { x: Mm(pw - 14.0).into(), y: Mm(y).into() }, bezier: false }], is_closed: false },
        });
    };
    let title = tr("Traverse Adjustment Report");
    put(&mut pages, y, 14.0, 17.0, true, &title);
    put(&mut pages, y + 2.0, 200.0, 7.5, false, &crate::tf!("Client: {}", "Client, Client Company, Address 1"));
    put(&mut pages, y - 2.0, 200.0, 7.5, false, &crate::tf!("Prepared by: {}", "Preparer, Your Company Name, 123 Main Street"));
    line(&mut pages, &mut y, 6.0);
    put(&mut pages, y, 14.0, 8.5, false, &report_route(info));
    line(&mut pages, &mut y, 3.5);
    rule(&mut pages, y, (0.106, 0.631, 0.886), 1.2);
    line(&mut pages, &mut y, 7.0);
    let applied = a.methods.iter().find(|r| r.method == Some(info.applied)).unwrap_or(&a.input);
    let [ap, ae, _, _, aa, aper] = summary_texts(&applied.summary, info.metric);
    let [ip, ie, ..] = summary_texts(&a.input.summary, info.metric);
    let kpis = [
        (tr("Applied method"), tr(info.applied.name()), String::new()),
        (tr("Precision"), ap, crate::tf!("input {}", ip).into_owned()),
        (tr("Error Distance"), ae, crate::tf!("input {}", ie).into_owned()),
        (tr("Area"), aa, String::new()),
        (tr("Perimeter"), aper, String::new()),
    ];
    for (k, (l, v, g)) in kpis.iter().enumerate() {
        let x = 14.0 + k as f32 * 54.0;
        put(&mut pages, y, x, 7.5, false, l);
        put(&mut pages, y - 6.0, x, 13.0, false, v);
        if !g.is_empty() {
            put(&mut pages, y - 10.5, x, 7.0, false, g);
        }
    }
    line(&mut pages, &mut y, 18.0);
    put(&mut pages, y, 14.0, 11.0, true, &tr("Method comparison"));
    line(&mut pages, &mut y, 6.0);
    let sx = [14.0, 60.0, 100.0, 130.0, 170.0, 200.0, 240.0];
    for (k, c) in ["Method", "Precision", "Error", "Error Direction", "Angular", "Area", "Perimeter"].iter().enumerate() {
        put(&mut pages, y, sx[k], 8.0, true, &tr(c));
    }
    line(&mut pages, &mut y, 5.0);
    for r in a.all() {
        let on = r.method == Some(info.applied) || r.name == "Angular";
        put(&mut pages, y, sx[0], 8.0, on, &tr(&r.name));
        for (k, v) in summary_texts(&r.summary, info.metric).iter().enumerate() {
            put(&mut pages, y, sx[k + 1], 8.0, on, v);
        }
        line(&mut pages, &mut y, 4.5);
    }
    let tx = [10.0, 26.0, 46.0, 86.0, 126.0, 146.0, 166.0, 190.0, 210.0, 230.0, 250.0, 272.0];
    let heads = ["Side", "Method", "Occupied Point", "Ending Point", "Northing", "Easting", "Bearing", "Distance", "ΔX", "ΔY", "ΔAngle", "ΔDistance"];
    let sides = |pages: &mut Pages, y: &mut f32, names: &[&str]| {
        for (k, c) in heads.iter().enumerate() {
            put(pages, *y, tx[k], 7.5, true, &tr(c));
        }
        line(pages, y, 4.5);
        for (side, method, v) in report_side_rows(a, points, names, info.metric) {
            put(pages, *y, tx[0], 7.0, false, &side);
            put(pages, *y, tx[1], 7.0, false, &tr(&method));
            for (k, x) in v.iter().enumerate() {
                put(pages, *y, tx[k + 2], 6.5, false, x);
            }
            line(pages, y, 4.0);
        }
    };
    line(&mut pages, &mut y, 4.0);
    put(&mut pages, y, 14.0, 11.0, true, &crate::tf!("Sides — Input and {}", tr(info.applied.name())));
    line(&mut pages, &mut y, 6.0);
    sides(&mut pages, &mut y, &["Input", info.applied.name()]);
    let others: Vec<&Adjusted> = a.all().filter(|r| r.name != "Input" && r.method != Some(info.applied)).collect();
    if info.all && !others.is_empty() {
        let list = others.iter().map(|r| tr(&r.name)).collect::<Vec<_>>().join(", ");
        line(&mut pages, &mut y, 3.0);
        put(&mut pages, y, 14.0, 8.0, false, &crate::tf!("Appendix A — Side statistics of the other methods ({}) on the next page.", list));
        pages.turn();
        y = ph - 16.0;
        put(&mut pages, y, 14.0, 13.0, true, &tr("Appendix A — Other methods"));
        line(&mut pages, &mut y, 8.0);
        let names: Vec<&str> = others.iter().map(|r| r.name.as_str()).collect();
        sides(&mut pages, &mut y, &names);
    }
    pages.turn();
    let pages: Vec<PdfPage> = pages.done.into_iter().map(|ops| PdfPage::new(Mm(pw), Mm(ph), ops)).collect();
    let mut doc = PdfDocument::new(&title);
    doc.with_pages(pages);
    let mut warnings = Vec::new();
    doc.save(&PdfSaveOptions::default(), &mut warnings)
}

#[cfg(test)]
mod typed_unit_tests {
    use super::number;
    use crate::entities::common::{set_unit_context, unit_context, UnitContext};

    #[test]
    fn a_distance_cell_is_a_length() {
        let saved = unit_context();
        // A metre drawing.
        set_unit_context(UnitContext {
            insunits: 6,
            ..saved
        });
        let cm = number("250cm");
        let sum = number("=10/4");
        let angle = number("45d");
        set_unit_context(saved);
        assert!((cm.expect("250cm reads") - 2.5).abs() < 1e-12);
        assert_eq!(sum, Some(2.5));
        assert_eq!(angle, None, "an angle is not a distance");
    }
}
