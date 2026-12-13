//! The pit half of the drainage report: design pit centres against
//! as-built pit centres, pair by pair: dE, dN, the distance in plan and
//! the level difference, with design pits that have no shot and shots
//! that have no design pit listed at the end.
//!
//! Pairing: the same point ID first, then the nearest within the search
//! distance, closest pairs first. This is a small stand-in for the point
//! report's pairing (#4776 part 3) until both are in.

use super::surface::Shot;
use super::{signed, Align, Column, Report, Stats, Tolerance, Verdict, DIFF_DECIMALS};

/// What the pit check is told.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// How far an as-built centre may be from the design centre in plan,
    /// in mm.
    pub plan: f64,
    /// How far its level may be above / below the design level, in mm.
    pub level: Tolerance,
    /// The furthest apart (drawing units) a design pit and a shot with
    /// another ID are paired.
    pub search: f64,
    /// Millimetres in one drawing unit.
    pub mm_per_unit: f64,
}

impl Default for Settings {
    /// 50 mm in plan, ±10 mm level, 1 m search, a metre drawing.
    fn default() -> Self {
        Settings { plan: 50.0, level: Tolerance { above: 10.0, below: 10.0 }, search: 1.0, mm_per_unit: 1000.0 }
    }
}

/// One row: a pair, or a design pit or a shot left on its own.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub design: Option<Shot>,
    pub built: Option<Shot>,
    /// As-built minus design, mm (east, north); for a pair only.
    pub de_mm: Option<f64>,
    pub dn_mm: Option<f64>,
    /// The distance between them in plan, mm.
    pub distance_mm: Option<f64>,
    pub plan: Option<Verdict>,
    /// As-built level minus design, mm; none when either has no level.
    pub dz_mm: Option<f64>,
    pub level: Option<Verdict>,
}

impl Row {
    /// The result column: `OK`, `OFF`, `HIGH`, `LOW`, `NO SHOT`,
    /// `NO DESIGN`.
    pub fn result(&self) -> String {
        match (&self.design, &self.built) {
            (Some(_), None) => return "NO SHOT".into(),
            (None, Some(_)) => return "NO DESIGN".into(),
            _ => {}
        }
        let mut words = Vec::new();
        if self.plan == Some(Verdict::Above) {
            words.push("OFF");
        }
        match self.level {
            None => words.push("NO LEVEL"),
            Some(Verdict::Above) => words.push("HIGH"),
            Some(Verdict::Below) => words.push("LOW"),
            Some(Verdict::Within) => {}
        }
        if words.is_empty() {
            "OK".into()
        } else {
            words.join(" ")
        }
    }

    pub fn ok(&self) -> bool {
        self.result() == "OK"
    }
}

/// Pairs: (design index, as-built index), same ID first, then the
/// closest pairs within `search`, each pit and shot used once.
pub fn pair(design: &[Shot], built: &[Shot], search: f64) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    let mut used_d = vec![false; design.len()];
    let mut used_b = vec![false; built.len()];
    for (i, d) in design.iter().enumerate() {
        if let Some(j) = (0..built.len()).find(|&j| !used_b[j] && built[j].id == d.id) {
            used_d[i] = true;
            used_b[j] = true;
            pairs.push((i, j));
        }
    }
    let mut near: Vec<(f64, usize, usize)> = Vec::new();
    for (i, d) in design.iter().enumerate().filter(|(i, _)| !used_d[*i]) {
        for (j, b) in built.iter().enumerate().filter(|(j, _)| !used_b[*j]) {
            let dist = (b.east - d.east).hypot(b.north - d.north);
            if dist <= search + 1e-6 {
                near.push((dist, i, j));
            }
        }
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    for (_, i, j) in near {
        if !used_d[i] && !used_b[j] {
            used_d[i] = true;
            used_b[j] = true;
            pairs.push((i, j));
        }
    }
    pairs
}

/// The rows: each design pit in order (paired or not), then the shots
/// paired with none.
pub fn check(design: &[Shot], built: &[Shot], settings: &Settings) -> Vec<Row> {
    let pairs = pair(design, built, settings.search);
    let mut rows = Vec::new();
    let k = settings.mm_per_unit;
    for (i, d) in design.iter().enumerate() {
        let Some(&(_, j)) = pairs.iter().find(|p| p.0 == i) else {
            rows.push(Row { design: Some(d.clone()), built: None, de_mm: None, dn_mm: None, distance_mm: None, plan: None, dz_mm: None, level: None });
            continue;
        };
        let b = &built[j];
        let (de, dn) = ((b.east - d.east) * k, (b.north - d.north) * k);
        let distance = de.hypot(dn);
        let dz = match (b.level, d.level) {
            (Some(m), Some(z)) => Some((m - z) * k),
            _ => None,
        };
        rows.push(Row {
            design: Some(d.clone()),
            built: Some(b.clone()),
            de_mm: Some(de),
            dn_mm: Some(dn),
            distance_mm: Some(distance),
            plan: Some(Verdict::of(distance, Tolerance { above: settings.plan, below: settings.plan })),
            dz_mm: dz,
            level: dz.map(|v| Verdict::of(v, settings.level)),
        });
    }
    for (j, b) in built.iter().enumerate() {
        if !pairs.iter().any(|p| p.1 == j) {
            rows.push(Row { design: None, built: Some(b.clone()), de_mm: None, dn_mm: None, distance_mm: None, plan: None, dz_mm: None, level: None });
        }
    }
    rows
}

/// The pit report of `rows`: what the pipe report's text is followed by,
/// and the pits' own CSV. `design` and `built` say where the pits came
/// from (point groups).
pub fn report(rows: &[Row], design: &str, built: &str, unit: &str, settings: &Settings, decimals: usize) -> Report {
    let length = |v: f64| if unit.is_empty() { format!("{v:.decimals$}") } else { format!("{v:.decimals$} {unit}") };
    let header = vec![
        ("Design pits".to_string(), design.to_string()),
        ("As-built pits".to_string(), built.to_string()),
        ("Paired".to_string(), format!("by the same point ID, then the nearest within {}", length(settings.search))),
        ("Tolerance plan".to_string(), format!("{:.1} mm from the design centre", settings.plan)),
        (
            "Tolerance level".to_string(),
            format!("+{:.1} mm above, -{:.1} mm below", settings.level.above, settings.level.below),
        ),
    ];
    let mut columns = vec![Column::new("Design pit", Align::Left), Column::new("As-built", Align::Left)];
    for h in ["Easting", "Northing", "dE (mm)", "dN (mm)", "Dist (mm)", "Measured", "Design", "dZ (mm)"] {
        columns.push(Column::new(h, Align::Right));
    }
    columns.push(Column::new("Result", Align::Left));
    let mm = |v: Option<f64>| v.map_or_else(String::new, |v| signed(v, DIFF_DECIMALS));
    let level = |s: &Option<Shot>| s.as_ref().and_then(|s| s.level).map_or_else(String::new, |z| format!("{z:.decimals$}"));
    let table = rows
        .iter()
        .map(|r| {
            let at = r.built.as_ref().or(r.design.as_ref()).expect("a pit row has a design pit or a shot");
            vec![
                r.design.as_ref().map_or_else(String::new, |d| d.id.clone()),
                r.built.as_ref().map_or_else(String::new, |b| b.id.clone()),
                format!("{:.decimals$}", at.east),
                format!("{:.decimals$}", at.north),
                mm(r.de_mm),
                mm(r.dn_mm),
                r.distance_mm.map_or_else(String::new, |v| format!("{v:.1}")),
                level(&r.built),
                level(&r.design),
                mm(r.dz_mm),
                r.result(),
            ]
        })
        .collect();
    let distances: Vec<f64> = rows.iter().filter_map(|r| r.distance_mm).collect();
    let dzs: Vec<f64> = rows.iter().filter_map(|r| r.dz_mm).collect();
    let no_shot = rows.iter().filter(|r| r.built.is_none()).count();
    let no_design = rows.iter().filter(|r| r.design.is_none()).count();
    let mut notes = Vec::new();
    if no_shot + no_design > 0 {
        notes.push(format!("{no_shot} design pit(s) with no shot and {no_design} shot(s) with no design pit."));
    }
    notes.push("Easting / Northing = the as-built centre (the design centre when there is no shot).".into());
    notes.push("dE, dN, dZ = as-built - design. A pit on the limit is inside.".into());
    Report {
        title: "Drainage conformance report: pits".into(),
        header,
        columns,
        rows: table,
        statistics: vec![
            (
                "Distance from the design centre (mm)".into(),
                Stats::of(&distances, Tolerance { above: settings.plan, below: settings.plan }),
            ),
            ("Level difference (mm)".into(), Stats::of(&dzs, settings.level)),
        ],
        notes,
        breaks: Vec::new(),
    }
}
