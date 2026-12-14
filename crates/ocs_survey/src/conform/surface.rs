//! The pavement / surface conformance report: each as-built shot's level
//! against the design surface's level at the same spot, less a depth (a
//! layer 430 mm below finished surface, say; 0 for the surface itself).
//!
//! Shots off the design surface, and shots with no level, are listed as
//! such, never dropped.

use super::{signed, Align, Column, Report, Stats, Tolerance, Verdict};

/// A design surface as triangles, with a grid over them so a level is
/// found without walking every triangle.
pub struct Tin {
    triangles: Vec<[[f64; 3]; 3]>,
    origin: [f64; 2],
    cell: f64,
    columns: usize,
    rows: usize,
    /// The triangles over each grid cell (row major).
    cells: Vec<Vec<usize>>,
}

impl Tin {
    /// A surface of `triangles` (easting, northing, level of each corner).
    pub fn new(triangles: Vec<[[f64; 3]; 3]>) -> Tin {
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for t in &triangles {
            for v in t {
                lo = [lo[0].min(v[0]), lo[1].min(v[1])];
                hi = [hi[0].max(v[0]), hi[1].max(v[1])];
            }
        }
        if triangles.is_empty() {
            return Tin { triangles, origin: [0.0; 2], cell: 1.0, columns: 0, rows: 0, cells: Vec::new() };
        }
        // About two triangles a cell.
        let (w, h) = ((hi[0] - lo[0]).max(1e-6), (hi[1] - lo[1]).max(1e-6));
        let cell = ((w * h * 2.0) / triangles.len() as f64).sqrt().max(1e-3);
        let columns = ((w / cell).ceil() as usize).clamp(1, 4096);
        let rows = ((h / cell).ceil() as usize).clamp(1, 4096);
        let cell = (w / columns as f64).max(h / rows as f64);
        let mut tin = Tin { triangles, origin: lo, cell, columns, rows, cells: vec![Vec::new(); columns * rows] };
        for (i, t) in tin.triangles.iter().enumerate() {
            let (mut a, mut b) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for v in t {
                a = [a[0].min(v[0]), a[1].min(v[1])];
                b = [b[0].max(v[0]), b[1].max(v[1])];
            }
            let (c0, r0) = tin.cell_of(a[0], a[1]);
            let (c1, r1) = tin.cell_of(b[0], b[1]);
            for r in r0..=r1 {
                for c in c0..=c1 {
                    tin.cells[r * tin.columns + c].push(i);
                }
            }
        }
        tin
    }

    fn cell_of(&self, e: f64, n: f64) -> (usize, usize) {
        let c = ((e - self.origin[0]) / self.cell).floor().max(0.0) as usize;
        let r = ((n - self.origin[1]) / self.cell).floor().max(0.0) as usize;
        (c.min(self.columns - 1), r.min(self.rows - 1))
    }

    /// The surface's level at (`e`, `n`); none off the surface (outside
    /// it, or in a hole).
    pub fn level(&self, e: f64, n: f64) -> Option<f64> {
        if self.cells.is_empty() {
            return None;
        }
        let margin = 1e-9;
        let (lo, hi) = (self.origin, [self.origin[0] + self.cell * self.columns as f64, self.origin[1] + self.cell * self.rows as f64]);
        if e < lo[0] - margin || n < lo[1] - margin || e > hi[0] + margin || n > hi[1] + margin {
            return None;
        }
        let (c, r) = self.cell_of(e, n);
        self.cells[r * self.columns + c].iter().find_map(|&i| {
            let [a, b, c] = self.triangles[i];
            // Relative to the first corner, so survey coordinates keep
            // their precision.
            let (bx, by, cx, cy) = (b[0] - a[0], b[1] - a[1], c[0] - a[0], c[1] - a[1]);
            let (px, py) = (e - a[0], n - a[1]);
            let d = bx * cy - by * cx;
            if d.abs() < 1e-12 {
                return None;
            }
            let u = (px * cy - py * cx) / d;
            let v = (bx * py - by * px) / d;
            let eps = 1e-9;
            (u >= -eps && v >= -eps && u + v <= 1.0 + eps).then(|| a[2] + u * (b[2] - a[2]) + v * (c[2] - a[2]))
        })
    }
}

/// One as-built shot.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    /// Its point ID (name, or number when it has none).
    pub id: String,
    pub east: f64,
    pub north: f64,
    /// None for a point with no level.
    pub level: Option<f64>,
}

/// What a check found at one shot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Checked(Verdict),
    OffSurface,
    NoLevel,
}

impl Outcome {
    pub fn word(self) -> &'static str {
        match self {
            Outcome::Checked(v) => v.word(),
            Outcome::OffSurface => "OFF SURFACE",
            Outcome::NoLevel => "NO LEVEL",
        }
    }
}

/// One row of the report.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    pub east: f64,
    pub north: f64,
    /// Chainage and offset (positive right), when an alignment is given
    /// and the shot is square to it.
    pub chainage: Option<(f64, f64)>,
    pub measured: Option<f64>,
    /// The design level here: the surface less the depth.
    pub design: Option<f64>,
    /// Measured minus design, in millimetres.
    pub diff_mm: Option<f64>,
    pub outcome: Outcome,
}

/// How to check.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// How far below the design surface the checked layer is, in drawing
    /// units (0 for the surface itself).
    pub depth: f64,
    /// In millimetres.
    pub tolerance: Tolerance,
    /// Millimetres in one drawing unit (1000 in a metre drawing).
    pub mm_per_unit: f64,
}

/// Gives a shot's chainage and offset (positive right) from its easting
/// and northing; none when it is not square to the alignment.
pub type Chainage<'a> = &'a dyn Fn(f64, f64) -> Option<(f64, f64)>;

/// Checks each shot against `surface`, less the depth; with an
/// alignment, `chainage` gives each shot's chainage and offset.
pub fn check(
    shots: &[Shot],
    surface: &Tin,
    chainage: Option<Chainage<'_>>,
    settings: &Settings,
) -> Vec<Row> {
    shots
        .iter()
        .map(|s| {
            let design = surface.level(s.east, s.north).map(|z| z - settings.depth);
            let diff_mm = match (s.level, design) {
                (Some(m), Some(d)) => Some((m - d) * settings.mm_per_unit),
                _ => None,
            };
            let outcome = match (s.level, diff_mm) {
                (None, _) => Outcome::NoLevel,
                (_, None) => Outcome::OffSurface,
                (_, Some(d)) => Outcome::Checked(Verdict::of(d, settings.tolerance)),
            };
            Row {
                id: s.id.clone(),
                east: s.east,
                north: s.north,
                chainage: chainage.and_then(|f| f(s.east, s.north)),
                measured: s.level,
                design,
                diff_mm,
                outcome,
            }
        })
        .collect()
}

/// What the header names; nothing is filled in that the user did not
/// give or the drawing does not hold.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Header {
    pub date: String,
    pub drawing: String,
    pub surface: String,
    pub alignment: Option<String>,
    /// Which points: "All points" or a point group's name.
    pub points: String,
    /// The unit drawing lengths are in, after a number (`m`), if known.
    pub unit: String,
    pub reported_by: Option<String>,
}

/// The finished report of `rows`. Coordinates, levels and chainages are
/// written to `decimals`; differences in millimetres to one decimal.
pub fn report(rows: &[Row], header: &Header, settings: &Settings, decimals: usize) -> Report {
    let with_alignment = header.alignment.is_some();
    let unit = |v: f64| {
        if header.unit.is_empty() {
            format!("{v:.decimals$}")
        } else {
            format!("{v:.decimals$} {}", header.unit)
        }
    };
    let mut head = vec![
        ("Date".to_string(), header.date.clone()),
        ("Drawing".to_string(), header.drawing.clone()),
        ("Design surface".to_string(), header.surface.clone()),
    ];
    if let Some(a) = &header.alignment {
        head.push(("Alignment".into(), format!("{a} (offset + right, - left)")));
    }
    head.push(("Points".into(), format!("{} ({} shots)", header.points, rows.len())));
    head.push(("Depth below design".into(), unit(settings.depth)));
    head.push((
        "Tolerance".into(),
        format!("+{:.1} mm above, -{:.1} mm below", settings.tolerance.above, settings.tolerance.below),
    ));
    if let Some(by) = header.reported_by.as_ref().filter(|b| !b.trim().is_empty()) {
        head.push(("Reported by".into(), by.trim().to_string()));
    }

    let mut columns = vec![Column::new("Point", Align::Left)];
    if with_alignment {
        columns.push(Column::new("Chainage", Align::Right));
        columns.push(Column::new("Offset", Align::Right));
    }
    for h in ["Easting", "Northing", "Measured", "Design", "Diff (mm)"] {
        columns.push(Column::new(h, Align::Right));
    }
    columns.push(Column::new("Result", Align::Left));

    let number = |v: Option<f64>| v.map_or_else(String::new, |v| format!("{v:.decimals$}"));
    let table = rows
        .iter()
        .map(|r| {
            let mut cells = vec![r.id.clone()];
            if with_alignment {
                cells.push(number(r.chainage.map(|c| c.0)));
                cells.push(r.chainage.map_or_else(String::new, |c| signed(c.1, decimals)));
            }
            cells.push(format!("{:.decimals$}", r.east));
            cells.push(format!("{:.decimals$}", r.north));
            cells.push(number(r.measured));
            cells.push(number(r.design));
            cells.push(r.diff_mm.map_or_else(String::new, |d| signed(d, super::DIFF_DECIMALS)));
            cells.push(r.outcome.word().to_string());
            cells
        })
        .collect();

    let diffs: Vec<f64> = rows.iter().filter_map(|r| r.diff_mm).collect();
    let mut notes = Vec::new();
    let off = rows.iter().filter(|r| r.outcome == Outcome::OffSurface).count();
    if off > 0 {
        notes.push(format!("{off} shot(s) off the design surface: listed, not compared."));
    }
    let no_level = rows.iter().filter(|r| r.outcome == Outcome::NoLevel).count();
    if no_level > 0 {
        notes.push(format!("{no_level} shot(s) with no level: listed, not compared."));
    }
    if with_alignment {
        let beyond = rows.iter().filter(|r| r.chainage.is_none()).count();
        if beyond > 0 {
            notes.push(format!("{beyond} shot(s) beyond the ends of the alignment: no chainage."));
        }
    }
    notes.push("Diff = measured - design: + is high, - is low. A shot on the limit is inside.".into());

    Report {
        title: "Surface conformance report".into(),
        header: head,
        columns,
        rows: table,
        statistics: vec![("Level difference (mm)".into(), Stats::of(&diffs, settings.tolerance))],
        notes,
        breaks: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conform::{csv, text};

    const E: f64 = 500_000.0;
    const N: f64 = 6_000_000.0;

    /// A design surface 100 m square at survey coordinates: level 100.000
    /// at E 500,000, rising 2 % to the east (the level is
    /// 100 + 0.02 * (e - 500,000)), as two triangles.
    fn plane() -> Tin {
        let z = |x: f64| 100.0 + 0.02 * x;
        let v = |x: f64, y: f64| [E + x, N + y, z(x)];
        Tin::new(vec![
            [v(0.0, 0.0), v(100.0, 0.0), v(100.0, 100.0)],
            [v(0.0, 0.0), v(100.0, 100.0), v(0.0, 100.0)],
        ])
    }

    fn shot(id: &str, x: f64, y: f64, level: Option<f64>) -> Shot {
        Shot { id: id.into(), east: E + x, north: N + y, level }
    }

    fn settings(depth: f64) -> Settings {
        Settings { depth, tolerance: Tolerance::default(), mm_per_unit: 1000.0 }
    }

    #[test]
    fn levels_on_the_plane_and_off_it() {
        let tin = plane();
        assert!((tin.level(E + 50.0, N + 20.0).unwrap() - 101.0).abs() < 1e-9);
        assert!((tin.level(E + 25.0, N + 90.0).unwrap() - 100.5).abs() < 1e-9);
        // On the shared edge and on a corner.
        assert!((tin.level(E + 40.0, N + 40.0).unwrap() - 100.8).abs() < 1e-9);
        assert!((tin.level(E + 100.0, N + 100.0).unwrap() - 102.0).abs() < 1e-9);
        assert_eq!(tin.level(E - 0.01, N + 50.0), None);
        assert_eq!(tin.level(E + 50.0, N + 100.5), None);
    }

    /// A hole: a triangle missing from the surface.
    #[test]
    fn a_hole_is_off_the_surface() {
        let v = |x: f64, y: f64| [E + x, N + y, 50.0];
        let tin = Tin::new(vec![[v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0)]]);
        assert_eq!(tin.level(E + 8.0, N + 2.0), Some(50.0));
        assert_eq!(tin.level(E + 2.0, N + 8.0), None);
    }

    /// Shots inside, on and outside the tolerance, off the surface and
    /// with no level, on the surface itself (depth 0).
    #[test]
    fn shots_against_the_surface() {
        let tin = plane();
        // Design at x = 50 is 101.000.
        let shots = [
            shot("1", 50.0, 10.0, Some(101.004)),  // +4 inside
            shot("2", 50.0, 20.0, Some(101.015)),  // +15 on the limit: inside
            shot("3", 50.0, 30.0, Some(101.016)),  // +16 high
            shot("4", 50.0, 40.0, Some(100.985)),  // -15 on the limit: inside
            shot("5", 50.0, 50.0, Some(100.979)),  // -21 low
            shot("6", 150.0, 50.0, Some(101.0)),   // off the surface
            shot("7", 50.0, 60.0, None),           // no level
        ];
        let rows = check(&shots, &tin, None, &settings(0.0));
        let outcomes: Vec<Outcome> = rows.iter().map(|r| r.outcome).collect();
        use Verdict::*;
        assert_eq!(
            outcomes,
            [
                Outcome::Checked(Within),
                Outcome::Checked(Within),
                Outcome::Checked(Above),
                Outcome::Checked(Within),
                Outcome::Checked(Below),
                Outcome::OffSurface,
                Outcome::NoLevel
            ]
        );
        let diffs: Vec<Option<f64>> = rows.iter().map(|r| r.diff_mm.map(|d| (d * 10.0).round() / 10.0)).collect();
        assert_eq!(diffs, [Some(4.0), Some(15.0), Some(16.0), Some(-15.0), Some(-21.0), None, None]);
        assert_eq!(rows[5].design, None);
        assert!((rows[6].design.unwrap() - 101.0).abs() < 1e-9, "a shot with no level still shows the design");
    }

    /// A layer 430 mm under the design surface.
    #[test]
    fn a_depth_lowers_the_design() {
        let tin = plane();
        // At x = 25 the surface is 100.500; the layer is 100.070.
        let shots = [shot("A", 25.0, 50.0, Some(100.080)), shot("B", 25.0, 60.0, Some(100.050))];
        let rows = check(&shots, &tin, None, &settings(0.430));
        assert!((rows[0].design.unwrap() - 100.070).abs() < 1e-9);
        assert!((rows[0].diff_mm.unwrap() - 10.0).abs() < 1e-6);
        assert_eq!(rows[0].outcome, Outcome::Checked(Verdict::Within));
        assert!((rows[1].diff_mm.unwrap() - -20.0).abs() < 1e-6);
        assert_eq!(rows[1].outcome, Outcome::Checked(Verdict::Below));
    }

    /// An alignment running north along E 500,040 from chainage 1000: a
    /// shot east of it is right of it.
    fn along_north(e: f64, n: f64) -> Option<(f64, f64)> {
        let ch = n - N;
        (0.0..=100.0).contains(&ch).then_some((1000.0 + ch, e - (E + 40.0)))
    }

    fn sample_rows(with_alignment: bool, depth: f64) -> Vec<Row> {
        let tin = plane();
        let shots = [
            shot("101", 30.0, 12.5, Some(100.604)),  // design 100.600: +4
            shot("102", 50.0, 25.0, Some(100.990)),  // design 101.000: -10
            shot("103", 45.0, 37.5, Some(100.925)),  // design 100.900: +25
            shot("104", 120.0, 50.0, Some(102.0)),   // off the surface
        ];
        let f = along_north;
        check(&shots, &tin, with_alignment.then_some(&f as &dyn Fn(f64, f64) -> Option<(f64, f64)>), &settings(depth))
    }

    #[test]
    fn chainage_and_offset_from_an_alignment() {
        let rows = sample_rows(true, 0.0);
        assert_eq!(rows[0].chainage, Some((1012.5, -10.0)));
        assert_eq!(rows[1].chainage, Some((1025.0, 10.0)));
        assert_eq!(sample_rows(false, 0.0)[0].chainage, None);
    }

    fn header(alignment: bool) -> Header {
        Header {
            date: "2026-12-13".into(),
            drawing: "test.dwg".into(),
            surface: "Design".into(),
            alignment: alignment.then(|| "MC01".into()),
            points: "All points".into(),
            unit: "m".into(),
            reported_by: None,
        }
    }

    /// The whole text report, with an alignment; statistics by hand:
    /// +4, -10, +25: mean 19/3 = +6.333; squares about it 49/9 + 2401/9
    /// + 3136/9 = 5586/9, over n - 1 = 2: 931/3, sd = 17.616.
    #[test]
    fn the_report_with_an_alignment() {
        let rows = sample_rows(true, 0.0);
        let r = report(&rows, &header(true), &settings(0.0), 3);
        let s = r.statistics[0].1.clone().unwrap();
        assert_eq!(s.count, 3);
        assert!((s.mean - 19.0 / 3.0).abs() < 1e-6);
        assert!((s.sd.unwrap() - (931.0f64 / 3.0).sqrt()).abs() < 1e-6);
        assert_eq!((s.above, s.within, s.below), (1, 2, 0));
        let expected = "\
Surface conformance report
==========================

Date               : 2026-12-13
Drawing            : test.dwg
Design surface     : Design
Alignment          : MC01 (offset + right, - left)
Points             : All points (4 shots)
Depth below design : 0.000 m
Tolerance          : +15.0 mm above, -15.0 mm below

Point  Chainage   Offset     Easting     Northing  Measured   Design  Diff (mm)  Result
--------------------------------------------------------------------------------------------
101    1012.500  -10.000  500030.000  6000012.500   100.604  100.600       +4.0  OK
102    1025.000  +10.000  500050.000  6000025.000   100.990  101.000      -10.0  OK
103    1037.500   +5.000  500045.000  6000037.500   100.925  100.900      +25.0  HIGH
104    1050.000  +80.000  500120.000  6000050.000   102.000                      OFF SURFACE
--------------------------------------------------------------------------------------------

Level difference (mm)
  Count                   3
  Mean                 +6.3
  Standard deviation   17.6
  Minimum             -10.0
  Maximum             +25.0
  Above tolerance         1
  Within tolerance        2
  Below tolerance         0

1 shot(s) off the design surface: listed, not compared.
Diff = measured - design: + is high, - is low. A shot on the limit is inside.
";
        assert_eq!(text(&r), expected);
    }

    #[test]
    fn the_csv_without_an_alignment() {
        let rows = sample_rows(false, 0.43);
        let mut h = header(false);
        h.reported_by = Some("  A. Surveyor ".into());
        let r = report(&rows, &h, &settings(0.43), 3);
        assert!(!r.columns.iter().any(|c| c.heading == "Chainage"));
        assert!(r.header.contains(&("Reported by".into(), "A. Surveyor".into())));
        assert!(r.header.contains(&("Depth below design".into(), "0.430 m".into())));
        let written = csv(&r);
        let lines: Vec<&str> = written.lines().collect();
        assert_eq!(lines[0], "Point,Easting,Northing,Measured,Design,Diff (mm),Result");
        // With the 0.430 depth the design at 101 is 100.170.
        assert_eq!(lines[1], "101,500030.000,6000012.500,100.604,100.170,+434.0,HIGH");
        assert_eq!(lines[4], "104,500120.000,6000050.000,102.000,,,OFF SURFACE");
        assert_eq!(lines.len(), 5);
    }
}
