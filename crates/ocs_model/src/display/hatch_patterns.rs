// OpenCADStudio hatch pattern catalog — built from `assets/patterns/OpenCADStudio.pat`.
//
// Each `PatternEntry` wraps a parsed PAT pattern with:
//   - `gpu`       — `HatchPattern::Pattern(families)` for the shader
//   - `pat_lines` — exact PAT line definitions used for DXF export

use std::sync::OnceLock;

use crate::catalog::patterns::PatLineDef;
use crate::display::hatch_model::{HatchPattern, PatFamily};
use document::entities::{HatchPattern as DxfPattern, HatchPatternLine};
use document::types::Vector2;

// ── Public types ──────────────────────────────────────────────────────────

pub struct PatternEntry {
    pub name: String,
    pub description: String,
    /// GPU-ready pattern for the shader.
    pub gpu: HatchPattern,
    /// Exact PAT line families (used for DXF export).
    pub pat_lines: Vec<PatLineDef>,
}

// ── Catalog ───────────────────────────────────────────────────────────────

static CATALOG: OnceLock<Vec<PatternEntry>> = OnceLock::new();

pub fn catalog() -> &'static [PatternEntry] {
    CATALOG.get_or_init(build_catalog)
}

pub fn find(name: &str) -> Option<&'static PatternEntry> {
    catalog().iter().find(|e| e.name.eq_ignore_ascii_case(name))
}

// ── Imperial drawings ─────────────────────────────────────────────────────

/// What a catalog pattern's sizes are multiplied by in a drawing with this
/// MEASUREMENT. The bundled pattern file is metric. A drawing with
/// MEASUREMENT 0 (imperial) takes its patterns in inches, 1/25.4 the size,
/// as the imperial pattern file of the Reference Application holds them.
/// The ISO patterns are millimetre patterns in both files and keep their
/// size, and so do the patterns of a user's own `.pat` file.
pub fn unit_factor(name: &str, measurement: i16) -> f64 {
    let upper = name.to_ascii_uppercase();
    let iso = upper.starts_with("ISO") || upper.starts_with("ACAD_ISO");
    if measurement == 0 && !iso && crate::catalog::patterns::is_bundled(name) {
        1.0 / 25.4
    } else {
        1.0
    }
}

/// The pattern for the shader at its size in a drawing with this
/// MEASUREMENT.
pub fn pattern_at(entry: &PatternEntry, measurement: i16) -> HatchPattern {
    let factor = unit_factor(&entry.name, measurement) as f32;
    match &entry.gpu {
        HatchPattern::Pattern(families) if factor != 1.0 => HatchPattern::Pattern(
            families
                .iter()
                .map(|family| PatFamily {
                    x0: family.x0 * factor,
                    y0: family.y0 * factor,
                    dx: family.dx * factor,
                    dy: family.dy * factor,
                    dashes: family.dashes.iter().map(|dash| dash * factor).collect(),
                    ..family.clone()
                })
                .collect(),
        ),
        pattern => pattern.clone(),
    }
}

/// [`pattern_at`] for the current drawing: its MEASUREMENT comes through
/// the unit context, which each message seeds from the active drawing.
pub fn drawing_pattern(entry: &PatternEntry) -> HatchPattern {
    pattern_at(entry, crate::display::unit_context::unit_context().measurement)
}

// ── DXF export ────────────────────────────────────────────────────────────

/// The pattern lines a hatch stores, at the pattern's size in the current
/// drawing (see [`drawing_pattern`]).
pub fn build_dxf_pattern(entry: &PatternEntry) -> DxfPattern {
    let factor = unit_factor(
        &entry.name,
        crate::display::unit_context::unit_context().measurement,
    );
    let mut pat = DxfPattern::new(&entry.name);
    pat.description = entry.description.clone();
    for ln in &entry.pat_lines {
        let angle_rad = (ln.angle_deg as f64).to_radians();
        // The catalog stores the step (dx = shift along the line, dy =
        // perpendicular spacing) in the pattern LINE-LOCAL frame. The DWG
        // `HatchPatternLine.offset` is a WORLD-space vector — that is how real
        // files store it and how `family_from_stored_line` reads it back (it
        // inverse-rotates by the line angle). Emitting the raw local step here
        // made the reader recover a rotated, too-dense spacing (e.g. ANSI31 at
        // 45° collapsed 3.175 → 2.245). Rotate local → world by the line angle
        // so the offset is format-correct and round-trips to the exact spacing.
        let (ca, sa) = (angle_rad.cos(), angle_rad.sin());
        let (ldx, ldy) = (ln.dx as f64 * factor, ln.dy as f64 * factor);
        pat.lines.push(HatchPatternLine {
            angle: angle_rad,
            base_point: Vector2::new(ln.x0 as f64 * factor, ln.y0 as f64 * factor),
            offset: Vector2::new(ldx * ca - ldy * sa, ldx * sa + ldy * ca),
            dash_lengths: ln.dashes.iter().map(|&d| d as f64 * factor).collect(),
        });
    }
    pat
}

// ── Builder ───────────────────────────────────────────────────────────────

fn build_catalog() -> Vec<PatternEntry> {
    let mut entries = vec![PatternEntry {
        name: "SOLID".into(),
        description: "Solid fill".into(),
        gpu: HatchPattern::Solid,
        pat_lines: vec![],
    }];

    for def in crate::catalog::patterns::catalog() {
        entries.push(PatternEntry {
            name: def.name.clone(),
            description: def.description.clone(),
            gpu: HatchPattern::Pattern(def.lines.iter().map(pat_line_to_family).collect()),
            pat_lines: def.lines.clone(),
        });
    }
    entries
}

fn pat_line_to_family(ln: &PatLineDef) -> PatFamily {
    PatFamily {
        angle_deg: ln.angle_deg,
        x0: ln.x0,
        y0: ln.y0,
        dx: ln.dx,
        dy: ln.dy,
        dashes: ln.dashes.clone(),
    }
}
