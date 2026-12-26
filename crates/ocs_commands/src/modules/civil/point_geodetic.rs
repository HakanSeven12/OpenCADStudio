//! CREATEPTGEODETICDIR: a COGO point a geodesic distance along a geodetic
//! azimuth from a start point, on the drawing coordinate system's ellipsoid.
//! The start and the computed point are echoed with their grid coordinates,
//! meridian convergence, scale factor and latitude/longitude. Drawing
//! (local) coordinates turn into grid coordinates by the drawing's
//! transformation (`LocalGrid`), else they are the grid coordinates.

use super::typed::{degrees, length};
use crate::command::{CadCommand, CmdResult, InputKind};
use crate::io::crs::CrsDefinition;
use glam::{DVec2, DVec3};
use proj4rs_geodesic::Geodesic;
use crate::command::result::DocumentEdit;

/// The drawing's local-to-grid transformation, as the drawing's GEODATA
/// keeps it: the local reference point (design point) sits at the grid
/// reference point; local axes turn by `rotation` (counter-clockwise, from
/// the north direction) and scale by the grid scale factor.
#[derive(Clone, Copy)]
pub struct LocalGrid {
    pub local: DVec2,
    pub grid: DVec2,
    pub rotation: f64,
    pub scale: Scale,
}

/// How the grid scale factor is found (GEODATA's scale estimation method).
#[derive(Clone, Copy)]
pub enum Scale {
    /// 1: unity.
    Unity,
    /// 2: the user's factor.
    User(f64),
    /// 3 and 4: the projection's point scale at the grid reference point
    /// (measured with 3; 4 gave the same near the reference point).
    ReferencePoint,
}

impl LocalGrid {
    /// From the drawing's GEODATA; none while its reference point is still
    /// a longitude/latitude (no transformation was set up). A set-up
    /// transformation the drawing settings switch off is left out by the
    /// caller.
    pub fn of(geo: &document::objects::GeoData) -> Option<LocalGrid> {
        let r = geo.reference_point;
        if r.x.abs() <= 180.0 && r.y.abs() <= 90.0 {
            return None;
        }
        let n = geo.north_direction;
        Some(LocalGrid {
            local: DVec2::new(geo.design_point.x, geo.design_point.y),
            grid: DVec2::new(r.x, r.y),
            rotation: n.x.atan2(n.y),
            scale: match geo.scale_estimation_method {
                2 => Scale::User(geo.user_scale_factor),
                3 | 4 => Scale::ReferencePoint,
                _ => Scale::Unity,
            },
        })
    }
}

enum Step {
    Start,
    Azimuth(DVec3),
    Distance(DVec3, f64),
    /// A distance given as two points: the first one.
    SecondPoint(DVec3, f64, DVec3),
    Description(DVec3),
    Elevation(DVec3, Option<String>),
}

pub struct GeodeticDirectCommand {
    crs: CrsDefinition,
    geodesic: Geodesic,
    /// The local-to-grid transformation and its grid scale factor.
    transform: Option<(LocalGrid, f64)>,
    step: Step,
    /// The azimuth, distance and description the prompts offer: the last ones
    /// given in this run.
    azimuth: f64,
    distance: f64,
    description: Option<String>,
    formats: Formats,
}

/// How the drawing's settings write the values the command shows
/// (measured: the azimuth takes the direction format and precision, the
/// distance and scale factor the unitless precision, the coordinates the
/// coordinate and grid coordinate precisions; the drawing coordinates
/// show the drawing's unit, a foot as `'`, the grid ones metres).
#[derive(Clone, Copy)]
pub struct Formats {
    unit: &'static str,
    /// Metres in one drawing unit: without a local transformation the
    /// drawing coordinates are the zone's grid coordinates in the drawing's
    /// unit (measured: a foot drawing at (4700', 4200') reports grid
    /// (1432.56m, 1280.16m)).
    unit_metres: f64,
    direction: Option<u32>,
    direction_places: usize,
    coordinate: usize,
    grid_coordinate: usize,
    unitless: usize,
}

impl Default for Formats {
    fn default() -> Self {
        Formats { unit: "m", unit_metres: 1.0, direction: None, direction_places: 4, coordinate: 4, grid_coordinate: 4, unitless: 3 }
    }
}

impl Formats {
    pub fn of(document: &document::CadDocument) -> Formats {
        let p = document::classes::aec::civil::ambient_precision(document);
        let d = Formats::default();
        let places = |v: Option<u32>, default: usize| v.map_or(default, |v| v as usize);
        let feet = matches!(document.header.insertion_units, 2 | 21);
        Formats {
            unit: if feet { "'" } else { d.unit },
            // ponytail: feet and metres only; a survey foot drawing too
            // converts with the international foot, as measured. The zone
            // is taken as metric.
            unit_metres: if feet { 0.3048 } else { 1.0 },
            direction: p.direction_format,
            direction_places: places(p.direction, d.direction_places),
            coordinate: places(p.coordinate, d.coordinate),
            grid_coordinate: places(p.grid_coordinate, d.grid_coordinate),
            unitless: places(p.unitless, d.unitless),
        }
    }

    /// An azimuth (degrees) in the drawing's direction format: 2468
    /// `30.000000 (d)`, 2469 `30°00'00"`, 2470 `30° 00' 00"`, 2471 `30.0000
    /// (dms)`; the places count minutes from 2 and seconds from 4.
    fn direction(&self, deg: f64) -> String {
        let places = self.direction_places;
        match self.direction {
            Some(2468) => format!("{deg:.places$} (d)"),
            Some(2471) => {
                let total = deg.abs() * 3600.0;
                let (d, m) = ((total / 3600.0).floor(), ((total % 3600.0) / 60.0).floor());
                let packed = d + m / 100.0 + (total - d * 3600.0 - m * 60.0) / 10000.0;
                format!("{}{packed:.places$} (dms)", if deg < 0.0 { "-" } else { "" })
            }
            format => {
                // ponytail: odd places round down to the even ones (only
                // 0, 2, 4 and 6 measured).
                let text = if places >= 4 {
                    dms(deg, places - 4)
                } else {
                    let unit = if places >= 2 { 60.0 } else { 3600.0 };
                    let total = (deg.abs() * 3600.0 / unit).round() * unit;
                    let (d, m) = ((total / 3600.0).floor(), ((total % 3600.0) / 60.0).round());
                    let sign = if deg < 0.0 && total > 0.0 { "-" } else { "" };
                    if places >= 2 { format!("{sign}{d}° {m:02}'") } else { format!("{sign}{d}°") }
                };
                if format == Some(2469) { text.replace(' ', "") } else { text }
            }
        }
    }
}

fn fixed(v: f64, places: usize) -> String {
    format!("{v:.places$}")
}

fn t(s: &'static str) -> String {
    crate::t!(s).into_owned()
}

/// `N40° 39' 27.90"`: the hemisphere letter and the angle's size.
pub fn hemisphere(v: f64, pos: char, neg: char) -> String {
    format!("{}{}", if v < 0.0 { neg } else { pos }, dms(v.abs(), 2))
}

/// `deg° mm' ss.ss"` with `places` decimals on the seconds; the sign leads
/// even when the degrees are zero.
pub fn dms(value: f64, places: usize) -> String {
    let scale = 10f64.powi(places as i32);
    let total = (value.abs() * 3600.0 * scale).round() / scale;
    let d = (total / 3600.0).floor();
    let m = ((total - d * 3600.0) / 60.0).floor();
    let s = total - d * 3600.0 - m * 60.0;
    let sign = if value < 0.0 && total > 0.0 { "-" } else { "" };
    let width = if places == 0 { 2 } else { places + 3 };
    format!("{sign}{d}° {m:02}' {s:0width$.places$}\"")
}

/// The central meridian of a transverse Mercator PROJ definition (`utm`
/// by its zone, `tmerc`/`etmerc` by `lon_0`).
fn tm_central_meridian(proj4: &str) -> Option<f64> {
    let value = |key: &str| proj4.split_whitespace().find_map(|p| p.strip_prefix(key));
    match value("+proj=")? {
        "utm" => value("+zone=")?.parse::<f64>().ok().map(|z| z * 6.0 - 183.0),
        "tmerc" | "etmerc" => Some(value("+lon_0=").and_then(|v| v.parse().ok()).unwrap_or(0.0)),
        _ => None,
    }
}

/// Grid convergence (degrees, grid north's direction from true north
/// negated, as the report gives it) at `lat`, `dlon` degrees from the
/// central meridian, on an ellipsoid of flattening `f` (Kruger's series).
fn tm_convergence(lat: f64, dlon: f64, f: f64) -> f64 {
    let (e, n) = ((f * (2.0 - f)).sqrt(), f / (2.0 - f));
    let alpha = [n / 2.0 - 2.0 * n * n / 3.0 + 5.0 * n.powi(3) / 16.0, 13.0 * n * n / 48.0 - 3.0 * n.powi(3) / 5.0, 61.0 * n.powi(3) / 240.0];
    let (tau, w) = (lat.to_radians().tan(), dlon.to_radians());
    let sigma = (e * (e * tau / (1.0 + tau * tau).sqrt()).atanh()).sinh();
    let tp = tau * (1.0 + sigma * sigma).sqrt() - sigma * (1.0 + tau * tau).sqrt();
    let (xi, eta) = (tp.atan2(w.cos()), (w.sin() / (tp * tp + w.cos().powi(2)).sqrt()).asinh());
    let (mut p, mut q) = (1.0, 0.0);
    for (k, a) in alpha.iter().enumerate() {
        let j = 2.0 * (k as f64 + 1.0);
        p += j * a * (j * xi).cos() * (j * eta).cosh();
        q += j * a * (j * xi).sin() * (j * eta).sinh();
    }
    ((tp * w.tan() / (1.0 + tp * tp).sqrt()).atan() + q.atan2(p)).to_degrees()
}

/// The factor from ground lengths to grid lengths at a place: the point scale
/// of the projection times the height factor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CombinedFactor {
    pub grid: f64,
    /// The mean radius of the ellipsoid there over that radius plus the height.
    pub height: f64,
}

impl CombinedFactor {
    pub fn factor(&self) -> f64 {
        self.grid * self.height
    }
}

/// The combined factor of the drawing's coordinate system at a point of the
/// drawing, its Z the height; none without a projected coordinate system or
/// outside the area of the projection.
pub fn combined_factor(document: &document::Document, at: DVec3) -> Option<CombinedFactor> {
    let crs = crate::io::crs::document_crs(document).ok().flatten().filter(|crs| !crs.is_geographic())?;
    let applied = document::classes::aec::civil::transformation_applied(document) != Some(false);
    let transform = crate::io::crs::model_space_geo_data(document).filter(|_| applied).and_then(LocalGrid::of);
    // Feet and metres are taken at their word. A survey drawing that says
    // another unit, or none, is in the unit of the system, as for `Formats`.
    let metres = match document.header.insertion_units {
        unit @ (2 | 6 | 21) => crate::entities::units::insunits_to_mm(unit).map_or(1.0, |mm| mm / 1000.0),
        _ => crs.to_meter(),
    };
    let to_system = metres / crs.to_meter();
    let height = at.z * metres;
    let (a, b) = crs.ellipsoid();
    let formats = Formats { unit_metres: to_system, ..Formats::default() };
    let c = GeodeticDirectCommand::new(crs, transform, formats);
    let on_grid = c.grid(at);
    let (lat, _) = c.geographic(on_grid)?;
    let grid = c.point_scale(on_grid)?;
    // The mean radius (of the meridian and across it) at this latitude.
    let radius = b / (1.0 - (1.0 - (b / a).powi(2)) * lat.to_radians().sin().powi(2));
    let found = CombinedFactor { grid, height: radius / (radius + height) };
    // Far outside its area a projection does not come back to where it left.
    let sound = |v: f64| (0.2..5.0).contains(&v);
    (sound(found.grid) && sound(found.height)).then_some(found)
}

impl GeodeticDirectCommand {
    pub fn new(crs: CrsDefinition, transform: Option<LocalGrid>, formats: Formats) -> Self {
        let (a, b) = crs.ellipsoid();
        let mut c = Self { geodesic: Geodesic::new(a, (a - b) / a), crs, transform: None, step: Step::Start, azimuth: 0.0, distance: 1.0, description: None, formats };
        c.transform = transform.map(|t| {
            let k = match t.scale {
                Scale::Unity => 1.0,
                Scale::User(k) => k,
                Scale::ReferencePoint => c.point_scale(t.grid.extend(0.0)).unwrap_or(1.0),
            };
            (t, k)
        });
        c
    }

    /// The grid coordinate of a local one.
    pub fn grid(&self, at: DVec3) -> DVec3 {
        match self.transform {
            Some((t, k)) => (t.grid + DVec2::from_angle(t.rotation).rotate(at.truncate() - t.local) * k).extend(0.0),
            None => DVec3::new(at.x * self.formats.unit_metres, at.y * self.formats.unit_metres, 0.0),
        }
    }

    /// The local coordinate of a grid one.
    fn local(&self, at: DVec3) -> DVec3 {
        match self.transform {
            Some((t, k)) => (t.local + DVec2::from_angle(-t.rotation).rotate(at.truncate() - t.grid) / k).extend(0.0),
            None => DVec3::new(at.x / self.formats.unit_metres, at.y / self.formats.unit_metres, at.z),
        }
    }

    /// Latitude and longitude of a grid coordinate.
    fn geographic(&self, at: DVec3) -> Option<(f64, f64)> {
        self.crs.to_base_geographic(at.x, at.y).ok().map(|(lon, lat)| (lat, lon))
    }

    /// The projection's scale at a grid coordinate: the grid length of a
    /// 1 m geodesic step east.
    fn point_scale(&self, at: DVec3) -> Option<f64> {
        let (lat, lon) = self.geographic(at)?;
        let (lat2, lon2, _) = self.geodesic.direct(lat, lon, 90.0, 1.0);
        let (x, y) = self.crs.from_base_geographic(lon2, lat2).ok()?;
        Some((x - at.x).hypot(y - at.y) * self.crs.to_meter())
    }

    /// A local coordinate's grid coordinate, latitude and longitude
    /// (degrees), point scale and meridian convergence (degrees: the grid
    /// direction of the meridian).
    pub fn geodetic(&self, local: DVec3) -> Option<(DVec3, f64, f64, f64, f64)> {
        let at = self.grid(local);
        let (lat, lon) = self.geographic(at)?;
        // Scale: grid over ellipsoid length of a short east step.
        let grid = |la: f64, lo: f64| self.crs.from_base_geographic(lo, la).unwrap_or((at.x, at.y));
        // A transverse Mercator zone's convergence in closed form (the
        // projection's series is off by 0.001": -3.2553" for -3.2542" at
        // 4700', 4200' in UTM 35N, which the report rounds the other way);
        // another projection's from a 1 m step north.
        let convergence = match tm_central_meridian(self.crs.proj4()) {
            Some(cm) => {
                let (a, b) = self.crs.ellipsoid();
                tm_convergence(lat, lon - cm, (a - b) / a)
            }
            None => {
                let (x, y) = grid(lat, lon);
                let (lat2, lon2, _) = self.geodesic.direct(lat, lon, 0.0, 1.0);
                let (n_x, n_y) = grid(lat2, lon2);
                -(n_x - x).atan2(n_y - y).to_degrees()
            }
        };
        let scale = self.point_scale(at).unwrap_or(1.0);
        Some((at, lat, lon, scale, convergence))
    }

    /// The four lines describing a local coordinate and its grid coordinate.
    fn describe(&self, local: DVec3) -> String {
        let Some((at, lat, lon, scale, convergence)) = self.geodetic(local) else { return String::new() };
        [
            crate::tf!("Northing: {}   Easting: {}", fixed(local.y, self.formats.coordinate) + self.formats.unit, fixed(local.x, self.formats.coordinate) + self.formats.unit).into_owned(),
            crate::tf!("Grid Northing: {}m   Grid Easting: {}m", fixed(at.y, self.formats.grid_coordinate), fixed(at.x, self.formats.grid_coordinate)).into_owned(),
            crate::tf!("Convergence: {}  Scale Factor: {}", dms(convergence, 2), fixed(scale, self.formats.unitless)).into_owned(),
            crate::tf!("Latitude: {}   Longitude: {}", hemisphere(lat, 'N', 'S'), hemisphere(lon, 'E', 'W')).into_owned(),
        ]
        .join("\n")
    }

    /// The local point `distance` (drawing units, measured: 1 in a foot
    /// drawing is 0.3048 m) along the geodesic leaving `from` at `azimuth`.
    fn travel(&self, from: DVec3, azimuth: f64, distance: f64) -> Option<DVec3> {
        let (lat, lon) = self.geographic(self.grid(from))?;
        let metres = if self.transform.is_some() { self.crs.to_meter() } else { self.formats.unit_metres };
        let (lat2, lon2, _) = self.geodesic.direct(lat, lon, azimuth, distance * metres);
        let (x, y) = self.crs.from_base_geographic(lon2, lat2).ok()?;
        Some(self.local(DVec3::new(x, y, 0.0)))
    }

    fn started(&mut self, at: DVec3) -> CmdResult {
        let at = DVec3::new(at.x, at.y, 0.0);
        self.step = Step::Azimuth(at);
        CmdResult::ReportMessage(self.describe(at))
    }

    fn distance_given(&mut self, from: DVec3, azimuth: f64, d: f64) -> CmdResult {
        if d < f64::EPSILON || d > 1e24 {
            self.step = Step::Distance(from, azimuth);
            return CmdResult::ReportError(t("Please enter a value greater than or equal to 2.220446E-16 and  less than or equal to 1.000000E+24"));
        }
        match self.travel(from, azimuth, d) {
            Some(at) => {
                self.azimuth = azimuth;
                self.distance = d;
                self.step = Step::Description(at);
                CmdResult::ReportMessage(self.describe(at))
            }
            None => {
                self.step = Step::Distance(from, azimuth);
                CmdResult::ReportError(t("Invalid input"))
            }
        }
    }
}

impl CadCommand for GeodeticDirectCommand {
    fn point_field(&self) -> Option<crate::command::PointField> {
        match self.step {
            Step::Description(_) => Some(crate::command::PointField::Description),
            Step::Elevation(..) => Some(crate::command::PointField::Elevation),
            _ => None,
        }
    }

    fn name(&self) -> &'static str {
        "CREATEPTGEODETICDIR"
    }

    fn prompt(&self) -> String {
        match &self.step {
            Step::Start => t("Please specify a location for the start point:"),
            Step::Azimuth(_) => crate::tf!("Geodetic azimuth <{}>:", self.formats.direction(self.azimuth)).into_owned(),
            Step::Distance(..) => crate::tf!("Geodesic distance <{}>:", fixed(self.distance, self.formats.unitless)).into_owned(),
            Step::SecondPoint(..) => t("Specify second point:"),
            Step::Description(_) => crate::tf!("Enter a point description <{}>:", self.description.as_deref().unwrap_or(".")).into_owned(),
            Step::Elevation(..) => t("Specify a point elevation <.>:"),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            // The distance also takes two points (measured).
            Step::Start | Step::Distance(..) | Step::SecondPoint(..) => InputKind::Point,
            _ => InputKind::FreeText,
        }
    }

    fn groups_undo(&self) -> bool {
        true
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            Step::Start => self.started(pt),
            Step::Distance(from, azimuth) => {
                self.step = Step::SecondPoint(from, azimuth, pt);
                CmdResult::NeedPoint
            }
            Step::SecondPoint(from, azimuth, first) => self.distance_given(from, azimuth, (pt - first).truncate().length()),
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let typed = text.trim();
        Some(match std::mem::replace(&mut self.step, Step::Start) {
            Step::Start => CmdResult::ReportError(t("Point or option keyword required.")),
            second @ Step::SecondPoint(..) => {
                self.step = second;
                return None;
            }
            Step::Azimuth(from) => {
                let a = if typed.is_empty() {
                    Some(self.azimuth)
                } else {
                    degrees(typed)
                };
                match a {
                    Some(a) if (-360.0..=360.0).contains(&a) => {
                        self.azimuth = a;
                        self.step = Step::Distance(from, a);
                        CmdResult::NeedPoint
                    }
                    Some(a) => {
                        self.step = Step::Azimuth(from);
                        CmdResult::ReportError(format!(
                            "{}\n{}",
                            crate::tf!("'Transparent Commands Angle Property' validation error - value '{:.4} (d)' out of range.", a),
                            t("Please enter a value greater than or equal to -360.0000 (d) and less than or equal to 360.0000 (d)")
                        ))
                    }
                    None => {
                        self.step = Step::Azimuth(from);
                        CmdResult::ReportError(t("Invalid input"))
                    }
                }
            }
            Step::Distance(from, azimuth) => match if typed.is_empty() {
                Some(self.distance)
            } else {
                length(typed)
            } {
                Some(d) => self.distance_given(from, azimuth, d),
                None => {
                    self.step = Step::Distance(from, azimuth);
                    CmdResult::ReportError(t("Requires numeric distance, second point, or option keyword."))
                }
            },
            Step::Description(at) => {
                let d = match typed {
                    "" => self.description.clone(),
                    "." => None,
                    t => Some(t.to_string()),
                };
                self.description = d.clone();
                self.step = Step::Elevation(at, d);
                CmdResult::NeedPoint
            }
            Step::Elevation(at, d) => {
                let elevation = match typed {
                    "" | "." => None,
                    _ => match length(typed) {
                        Some(z) => Some(z),
                        None => {
                            self.step = Step::Elevation(at, d);
                            return Some(CmdResult::ReportError(t("Invalid input")));
                        }
                    },
                };
                CmdResult::Edit(DocumentEdit::AddCogoPoint { position: at, description: d, elevation, echo: false, then: None })
            }
        })
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Start => CmdResult::Done,
            _ => self.on_text_input("").unwrap_or(CmdResult::NeedPoint),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drawing in an EPSG system and unit.
    fn drawing(code: u16, unit: i16) -> document::Document {
        let mut d = document::Document::new();
        d.header.insertion_units = unit;
        let crs = CrsDefinition::from_epsg(code).unwrap();
        crate::io::crs::set_document_crs(&mut d, &crs).unwrap();
        d
    }

    /// On the central meridian of a UTM zone the point scale is 0.9996; away
    /// from it, it grows with the square of the distance. 1000 m of height
    /// take off 157 parts in a million.
    #[test]
    fn the_combined_factor_is_the_grid_times_the_height() {
        let d = drawing(32756, 6);
        let at = |e: f64, z: f64| combined_factor(&d, DVec3::new(e, 6_900_000.0, z)).expect("a factor");
        let middle = at(500_000.0, 0.0);
        assert!((middle.grid - 0.9996).abs() < 1e-8, "{middle:?}");
        assert_eq!(middle.height, 1.0);
        // Redfearn's first terms, with the mean radius at 28 degrees south.
        let (away, r) = (100_000.0 / 0.9996, 6_366_161.0f64);
        let by_hand = 0.9996 * (1.0 + (away / r).powi(2) / 2.0);
        assert!((at(600_000.0, 0.0).grid - by_hand).abs() < 1e-8, "{:?} {by_hand}", at(600_000.0, 0.0));
        let high = at(500_000.0, 1000.0);
        assert!((high.height - r / (r + 1000.0)).abs() < 1e-7, "{high:?}");
        assert_eq!(high.factor(), high.grid * high.height);
        assert!((high.factor() - 0.999_442_9).abs() < 1e-6);
        assert_eq!(combined_factor(&document::Document::new(), DVec3::ZERO), None);
    }

    /// Feet count as feet; a drawing in another unit is taken in metres, as
    /// survey drawings are.
    #[test]
    fn the_combined_factor_knows_the_unit_of_the_drawing() {
        let place = DVec3::new(600_000.0, 6_900_000.0, 300.0);
        let metres = combined_factor(&drawing(32756, 6), place).unwrap();
        let feet = combined_factor(&drawing(32756, 2), place / 0.3048).unwrap();
        assert!((metres.factor() - feet.factor()).abs() < 1e-8, "{metres:?} {feet:?}");
        for unit in [0, 1, 4] {
            assert_eq!(combined_factor(&drawing(32756, unit), place), Some(metres), "{unit}");
        }
    }

    #[test]
    fn lands_where_measured() {
        // UTM zone 35N (EPSG:32635): 1000 m at 45° from (500000, 4500000).
        let mut c = GeodeticDirectCommand::new(CrsDefinition::from_epsg(32635).unwrap(), None, Formats::default());
        c.on_point(DVec3::new(500000.0, 4500000.0, 0.0));
        c.on_text_input("45");
        c.on_text_input("1000");
        let Step::Description(p) = c.step else { panic!("no point") };
        assert!((p.x - 500706.8239).abs() < 1e-3 && (p.y - 4500706.8239).abs() < 1e-3);
        assert_eq!(dms(-0.7462917, 2), "-0° 44' 46.65\"");
        assert_eq!(dms(0.0, 0), "0° 00' 00\"");
        // Local (123.5, 456.25) at grid (501234.5, 4501234.25), turned -25.5°,
        // user scale 0.9998: local (300, 200) is grid (501283.4780, 4500927.0388).
        let t = LocalGrid { local: DVec2::new(123.5, 456.25), grid: DVec2::new(501234.5, 4501234.25), rotation: (-25.5f64).to_radians(), scale: Scale::User(0.9998) };
        let c = GeodeticDirectCommand::new(CrsDefinition::from_epsg(32635).unwrap(), Some(t), Formats::default());
        let g = c.grid(DVec3::new(300.0, 200.0, 0.0));
        assert!((g.x - 501283.4780).abs() < 1e-3 && (g.y - 4500927.0388).abs() < 1e-3);
        let l = c.local(g);
        assert!((l.x - 300.0).abs() < 1e-9 && (l.y - 200.0).abs() < 1e-9);
    }
}
