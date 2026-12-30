use std::cell::Cell;
use std::collections::HashSet;

use crate::entities::object::{GripDef, GripShape, PropValue, Property};
use crate::entities::text_support::{resolve_text_style, ResolvedTextStyle};
use crate::display::wire_model::PatternStationPiece;

pub const VARIES_LABEL: &str = "*VARIES*";

/// Linear / angular unit format pulled from the document header so the
/// per-thread properties pipeline can format values consistently without
/// passing the document through every callsite.
#[derive(Clone, Copy)]
pub struct UnitContext {
    /// LUNITS — 1=Sci, 2=Decimal, 3=Engineering, 4=Architectural, 5=Fractional
    pub lunits: i16,
    /// LUPREC — decimal places (linear)
    pub luprec: i16,
    /// AUNITS — 0=Decimal degrees, 1=DMS, 2=Grad, 3=Rad, 4=Surveyor. Surfaced
    /// via `format_angle`, which is read on demand by code that already
    /// formats angular values via radians.
    #[allow(dead_code)]
    pub aunits: i16,
    /// AUPREC — decimal places (angular)
    #[allow(dead_code)]
    pub auprec: i16,
    /// ANGBASE — the world direction that a written angle of zero points in,
    /// in radians. Applies to directions, never to angular sizes.
    pub angbase: f64,
    /// ANGDIR — true when written angles grow clockwise.
    pub angdir_cw: bool,
    /// DIMZIN — zero suppression; its 8 bit drops the trailing zeros of a
    /// decimal length or angle (`3.5000` → `3.5`, `1.0000` → `1`).
    pub dimzin: i16,
    /// INSUNITS — the unit a drawing unit stands for (0 = unitless).
    pub insunits: i16,
    /// MEASUREMENT — 0 imperial, 1 metric. Tells a unitless drawing which
    /// system a bare number belongs to.
    pub measurement: i16,
    /// UNITMODE — 1 writes feet, inches and fractions in the form they are
    /// typed (`1'5-1/2"`), 0 in the display form (`1'-5 1/2"`).
    pub unitmode: i16,
}

impl UnitContext {
    /// The settings as this drawing holds them. Every place that formats or
    /// reads a number seeds the context from here, so none of them can be
    /// working from a different idea of the drawing's conventions.
    pub fn from_header(header: &document::document::HeaderVariables) -> Self {
        Self {
            lunits: header.linear_unit_format,
            luprec: header.linear_unit_precision,
            aunits: header.angular_unit_format,
            auprec: header.angular_unit_precision,
            angbase: header.angle_base,
            angdir_cw: header.angle_direction != 0,
            dimzin: header.dim_zero_suppression,
            insunits: header.insertion_units,
            measurement: header.measurement,
            unitmode: header.unit_mode,
        }
    }
}

impl UnitContext {
    /// What a thread reads before any drawing seeds it, and what `default()`
    /// gives: one value, so the two cannot disagree (MEASUREMENT 1, metric).
    const DEFAULT: Self = Self {
        lunits: 2,
        luprec: 4,
        aunits: 0,
        auprec: 0,
        angbase: 0.0,
        angdir_cw: false,
        dimzin: 0,
        insunits: 0,
        measurement: 1,
        unitmode: 0,
    };
}

impl Default for UnitContext {
    fn default() -> Self {
        Self::DEFAULT
    }
}

thread_local! {
    static UNIT_CTX: Cell<UnitContext> = const { Cell::new(UnitContext::DEFAULT) };
}

thread_local! {
    /// Text styles that fix their own height, by lowercased name.
    ///
    /// A style with a non-zero height fixes the size of everything drawn in it
    /// — the CAD that writes the file skips the height prompt for such a style,
    /// and the properties palette shows the height without letting it be
    /// changed. The panel builders are handed an entity, not the document it
    /// came from, so the lookup rides here beside the unit context, seeded from
    /// the same place.
    static FIXED_TEXT_HEIGHTS: std::cell::RefCell<rustc_hash::FxHashMap<String, f64>> =
        std::cell::RefCell::new(rustc_hash::FxHashMap::default());
    /// Every text style resolved, for text measured without the document at
    /// hand (justification changes, attribute placement).
    static STYLES: std::cell::RefCell<rustc_hash::FxHashMap<String, ResolvedTextStyle>> =
        std::cell::RefCell::new(rustc_hash::FxHashMap::default());
}

/// Record which text styles fix their height, from the drawing's style table.
pub fn set_fixed_text_heights(document: &document::Document) {
    FIXED_TEXT_HEIGHTS.with(|cell| {
        let mut map = cell.borrow_mut();
        map.clear();
        for style in document.text_styles.iter() {
            if style.height > 0.0 {
                map.insert(style.name.to_ascii_lowercase(), style.height);
            }
        }
    });
    STYLES.with(|cell| {
        let mut map = cell.borrow_mut();
        map.clear();
        for style in document.text_styles.iter() {
            let resolved = resolve_text_style(&style.name, document);
            map.insert(style.name.to_ascii_lowercase(), resolved);
        }
    });
}

/// `style` resolved (Standard when unnamed); with no font when unknown.
pub fn text_style(style: &str) -> ResolvedTextStyle {
    let key = match style.trim() {
        "" => "standard".to_string(),
        name => name.to_ascii_lowercase(),
    };
    STYLES.with(|cell| cell.borrow().get(&key).cloned().unwrap_or_default())
}

/// The height `style` fixes, or `None` when it leaves the height to the entity.
pub fn style_fixed_height(style: &str) -> Option<f64> {
    let key = style.trim().to_ascii_lowercase();
    FIXED_TEXT_HEIGHTS.with(|cell| cell.borrow().get(&key).copied())
}

/// Set the per-thread unit context. Properties helpers consult it when
/// they format f64 values into display strings.
pub fn set_unit_context(ctx: UnitContext) {
    UNIT_CTX.with(|c| c.set(ctx));
}

/// Runs `f` with DIMZIN off: a command-line measurement shows every place
/// LUPREC asks for (`Area = 5000.0000`); zero suppression is for the
/// Properties palette. Feet and inches keep the form the command line has
/// always written, no zero feet and the inches always (`6"`, `1'-0"`):
/// DIMZIN 3, where 0 would drop the zero inches too.
pub fn with_all_places<T>(f: impl FnOnce() -> T) -> T {
    with_unit_context(
        UnitContext {
            dimzin: 3,
            ..unit_context()
        },
        f,
    )
}

/// Runs `f` with the trailing zeros of each number dropped (`100`, `1'`),
/// whatever DIMZIN says: the form of a dimensional constraint's text.
pub fn without_trailing_zeros<T>(f: impl FnOnce() -> T) -> T {
    with_unit_context(
        UnitContext {
            dimzin: 8,
            ..unit_context()
        },
        f,
    )
}

/// Runs `f` with the unit settings `ctx`, then puts the thread's own back.
pub fn with_unit_context<T>(ctx: UnitContext, f: impl FnOnce() -> T) -> T {
    let saved = unit_context();
    set_unit_context(ctx);
    let out = f();
    set_unit_context(saved);
    out
}

pub fn unit_context() -> UnitContext {
    UNIT_CTX.with(|c| c.get())
}

/// Format a linear length using LUNITS, LUPREC and DIMZIN, through the one
/// length formatter ([`crate::entities::length_text`]). Architectural and
/// fractional lengths count 1 unit as 1 inch.
pub fn format_length(value: f64) -> String {
    use crate::entities::length_text::{length_text, LengthStyle};
    length_text(value, &LengthStyle::drawing(&unit_context()))
}

/// Drop the sign from a formatted number whose digits all rounded to zero. A
/// rotation leaves coordinates like -1e-15 behind, which read as `-0.0000`.
pub fn without_negative_zero(text: String) -> String {
    match text.strip_prefix('-') {
        Some(rest)
            if rest.chars().any(|c| c.is_ascii_digit())
                && !rest.chars().any(|c| matches!(c, '1'..='9')) =>
        {
            rest.to_string()
        }
        _ => text,
    }
}

/// A coordinate typed into a dialog field, as a plain decimal at the drawing's
/// LUPREC. Fields like these are typed straight back, so they print a number
/// every length parser reads rather than the drawing's formatted length style.
pub fn coordinate_text(value: f64, precision: i16) -> String {
    let precision = precision.clamp(0, 8) as usize;
    without_negative_zero(format!("{:.*}", precision, value))
}

/// `value` at `precision` decimals, a tie rounding away from zero as the
/// drawing's own readouts do (878.90625 → 878.9063); plain `{:.4}` rounds a
/// tie to even. A decimal tie stored a hair off (1.005 → 1.01) is settled
/// the way the dimension text settles it.
fn fixed(value: f64, precision: usize) -> String {
    let scale = 10f64.powi(precision as i32);
    if (value * scale).is_finite() {
        crate::entities::dimension::decimal_text(value, precision)
    } else {
        format!("{:.*}", precision, value)
    }
}

/// Drop the trailing zeros of a decimal (and a bare point) when DIMZIN asks
/// for it, as the drawing writes its decimal lengths and angles.
fn trailing_zeros(text: String, dimzin: i16) -> String {
    if dimzin & 8 == 0 || !text.contains('.') {
        return text;
    }
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A dimensionless decimal (a linetype scale) at the drawing's linear
/// precision, whatever its linear unit format. A scale is a factor, not a
/// length, so it takes more places when LUPREC would round it away: 0.05 at
/// LUPREC 0 reads `0.05`, not `0`.
pub fn format_decimal(value: f64) -> String {
    let ctx = unit_context();
    let mut precision = ctx.luprec.max(0).min(15) as usize;
    let tolerance = 1e-9 * value.abs().max(1.0);
    while precision < 10 && value.is_finite() {
        let scale = 10f64.powi(precision as i32);
        if ((value * scale).round() / scale - value).abs() <= tolerance {
            break;
        }
        precision += 1;
    }
    without_negative_zero(trailing_zeros(fixed(value, precision), ctx.dimzin))
}

/// Format an area with the drawing's linear precision. Area stays a decimal
/// scalar even when linear distances use architectural or fractional notation.
/// Engineering and architectural units count 1 unit as 1 inch, so their area
/// also reads in square feet: `576 sq in (4 sq ft)`.
pub fn format_area(value: f64) -> String {
    let ctx = unit_context();
    if matches!(ctx.lunits, 3 | 4) {
        return format!(
            "{} sq in ({} sq ft)",
            format_area_value(value),
            format_area_value(value / 144.0)
        );
    }
    format_area_value(value)
}

/// An area as a bare number at the drawing's linear precision, for a value
/// that is typed back (a prompt's default).
pub fn format_area_value(value: f64) -> String {
    let ctx = unit_context();
    let precision = ctx.luprec.max(0).min(15) as usize;
    if ctx.lunits == 1 {
        crate::entities::dimension::scientific_text(value, precision)
    } else {
        trailing_zeros(fixed(value, precision), ctx.dimzin)
    }
}

/// Format an angle (input in radians) using AUNITS / AUPREC.
pub fn format_angle(value_rad: f64) -> String {
    without_negative_zero(format_signed_angle(value_rad))
}

fn format_signed_angle(value_rad: f64) -> String {
    let ctx = unit_context();
    let prec = ctx.auprec.max(0).min(15) as usize;
    match ctx.aunits {
        1 => dms(value_rad.to_degrees(), prec),
        2 => {
            let g = value_rad.to_degrees() / 0.9;
            format!("{}g", fixed(g, prec))
        }
        3 => format!("{}r", fixed(value_rad, prec)),
        4 => surveyor(value_rad, prec, ctx.unitmode & 1 != 0),
        // Decimal degrees carry no mark.
        _ => trailing_zeros(fixed(value_rad.to_degrees(), prec), ctx.dimzin),
    }
}

/// Degrees / minutes / seconds. Each part carries its own mark — `d`, `'`, `"`
/// — so the written angle says which convention it is in. The precision
/// counts the parts as the drawing does: 0 whole degrees (`27d`), 1–2 adds
/// minutes (`26d34'`), 3–4 adds seconds (`26d33'54"`), and every step past 4
/// a decimal of the seconds.
fn dms(degrees: f64, prec: usize) -> String {
    let sign = if degrees < 0.0 { "-" } else { "" };
    let a = degrees.abs();
    let decimals = prec.saturating_sub(4).min(11);
    // Round before splitting so seconds carry into minutes and degrees.
    let unit = dms_unit_seconds(prec);
    let label = match prec {
        0 => 0,
        1 | 2 => 1,
        _ => 2,
    };
    let ticks = (a * 3600.0 / unit).round() * unit;
    let d = (ticks / 3600.0).trunc();
    let rest = ticks - d * 3600.0;
    let m = (rest / 60.0).trunc();
    let s = rest - m * 60.0;
    match label {
        0 => format!("{}{:.0}d", sign, d),
        1 => format!("{}{:.0}d{:.0}'", sign, d, m),
        _ => format!("{}{:.0}d{:.0}'{:.*}\"", sign, d, m, decimals, s),
    }
}

/// The seconds one step of a degrees/minutes/seconds angle at `prec` is:
/// a degree, a minute, a second, then a decimal of it per step past 4.
fn dms_unit_seconds(prec: usize) -> f64 {
    match prec {
        0 => 3600.0,
        1 | 2 => 60.0,
        _ => 10f64.powi(-(prec.saturating_sub(4).min(11) as i32)),
    }
}

/// Surveyor's units: a bearing away from north or south, toward east or west,
/// so the angle is never more than a quarter turn — `N 45d0'0" E`. In the
/// input form (UNITMODE 1) the parts have no spaces — `N45d0'0"E` — as the
/// bearing is typed.
///
/// Due north, south, east and west have no bearing to quote and are written as
/// the single letter, which is also what keeps a 90° angle from reading as the
/// contradictory `N 90d0'0" E`.
fn surveyor(value_rad: f64, prec: usize, input_form: bool) -> String {
    // Quantize as the bearing is written, before choosing a cardinal or
    // quadrant: steps per degree.
    let scale = 3600.0 / dms_unit_seconds(prec);
    let turn = 360.0 * scale;
    let ticks = (value_rad.to_degrees().rem_euclid(360.0) * scale)
        .round()
        .rem_euclid(turn);
    let at = |degrees: f64| (ticks - degrees * scale).abs() < 0.5;
    if at(0.0) {
        return "E".into();
    }
    if at(90.0) {
        return "N".into();
    }
    if at(180.0) {
        return "W".into();
    }
    if at(270.0) {
        return "S".into();
    }
    let deg = ticks / scale;
    // Measured from the nearer pole, toward the side the angle falls on.
    let (pole, bearing, side) = if deg < 90.0 {
        ("N", 90.0 - deg, "E")
    } else if deg < 180.0 {
        ("N", deg - 90.0, "W")
    } else if deg < 270.0 {
        ("S", 270.0 - deg, "W")
    } else {
        ("S", deg - 270.0, "E")
    };
    let gap = if input_form { "" } else { " " };
    format!("{pole}{gap}{}{gap}{side}", dms(bearing, prec))
}

// ── Reading numbers back ───────────────────────────────────────────────────
//
// The inverses of the formatters above, kept beside them so the pair cannot
// drift: whatever the drawing writes, it can be handed back. Reading is the
// looser of the two: `entry::parse_entry` reads each value, so it also takes
// the shorthands people type, unit names and arithmetic.

/// Read a length in drawing units: plain decimals, feet-and-inches,
/// fractions, unit names (`2m`, `30cm`) and arithmetic, as
/// [`parse_entry`](super::entry::parse_entry) reads them. In a feet-inch
/// display (LUNITS 3 or 4) the marks `'` and `"` count one unit as one inch;
/// in other displays they convert to the drawing's unit.
///
/// A top-level comma is refused: some callers hand this text that may be a
/// coordinate (`300,50`), where the comma separates the parts.
/// [`parse_typed_length`] takes a decimal comma. On `None`,
/// [`last_entry_error`](super::entry::last_entry_error) says why.
pub fn parse_length(text: &str) -> Option<f64> {
    super::entry::parse_entry_without_comma(text, super::entry::LENGTH).ok()
}

/// Largest magnitude a typed length or angle may have. Rust's float parser
/// accepts `inf`, `nan` and overflowing exponents; geometry built from those,
/// or from values whose differences overflow, breaks downstream tolerance and
/// intersection math.
pub const MAX_TYPED_MAGNITUDE: f64 = 1e15;

pub fn typed_value_in_range(value: f64) -> bool {
    value.is_finite() && value.abs() <= MAX_TYPED_MAGNITUDE
}

/// Read an angular size, in radians, as
/// [`parse_entry`](super::entry::parse_entry) reads it.
///
/// A mark decides the convention — `g` grads, `r` radians, `d`/`'`/`"`
/// degrees-minutes-seconds, compass letters a surveyor's bearing; unit names
/// (`deg`, `rad`, `grad`) and arithmetic also read. A bare number is read in
/// whatever convention the drawing is set to, so what the readout shows can
/// be typed straight back. A top-level comma is refused, as in
/// [`parse_length`].
pub fn parse_angle(text: &str) -> Option<f64> {
    super::entry::parse_entry_without_comma(text, super::entry::EntryKind::Angle).ok()
}

/// Degrees, minutes and seconds, each part optional after the first:
/// `45`, `45d`, `45d20'`, `45d20'6"`.
fn parse_dms(upper: &str) -> Option<f64> {
    let (sign, rest) = match upper.strip_prefix('-') {
        Some(rest) => (-1.0, rest.trim_start()),
        None => (1.0, upper),
    };
    let (degrees, rest) = match rest.find(['D', '°']) {
        Some(at) => (
            rest[..at].trim().parse::<f64>().ok()?,
            rest[at + rest[at..].chars().next()?.len_utf8()..].trim(),
        ),
        None => (rest.trim().parse::<f64>().ok()?, ""),
    };
    let (minutes, rest) = match rest.split_once('\'') {
        Some((minutes, rest)) if !minutes.trim().is_empty() => {
            (minutes.trim().parse::<f64>().ok()?, rest.trim())
        }
        Some((_, rest)) => (0.0, rest.trim()),
        None => (0.0, rest),
    };
    let seconds = match rest.trim_end_matches('"').trim() {
        "" => 0.0,
        seconds => seconds.parse::<f64>().ok()?,
    };
    Some(sign * (degrees + minutes / 60.0 + seconds / 3600.0))
}

/// A bearing in radians: a surveyor's bearing (see [`parse_surveyor`]) or a
/// lone `E` or `W`. `None` when `text` is not one. The typed-entry reader
/// tries this before arithmetic, since a bearing takes none.
pub(super) fn parse_bearing(text: &str) -> Option<f64> {
    let upper = text.trim().to_ascii_uppercase();
    match upper.as_str() {
        "E" => Some(0.0),
        "W" => Some(std::f64::consts::PI),
        _ if upper.starts_with(['N', 'S']) => parse_surveyor(&upper),
        _ => None,
    }
}

/// A surveyor's bearing — `N45D20'6"E`, or a lone `N` / `S` for due north and
/// south. The inverse of [`surveyor`].
fn parse_surveyor(upper: &str) -> Option<f64> {
    let pole = upper.chars().next()?;
    let body = upper[1..].trim();
    if body.is_empty() {
        return Some(if pole == 'N' {
            std::f64::consts::FRAC_PI_2
        } else {
            3.0 * std::f64::consts::FRAC_PI_2
        });
    }
    let side = body.chars().last()?;
    if !matches!(side, 'E' | 'W') {
        return None;
    }
    let bearing = parse_dms(body[..body.len() - 1].trim())?;
    let degrees = match (pole, side) {
        ('N', 'E') => 90.0 - bearing,
        ('N', _) => 90.0 + bearing,
        (_, 'W') => 270.0 - bearing,
        _ => 270.0 + bearing,
    };
    Some(degrees.to_radians())
}

/// Read a length typed at a command prompt.
///
/// Same forms as [`parse_length`], plus the comma some keyboards put where a
/// decimal point belongs. A prompt asking for one value has no other
/// use for a top-level comma, so taking it here is safe in a way it would not
/// be inside a coordinate, where the comma separates the axes. A comma inside
/// parentheses separates function arguments.
pub fn parse_typed_length(text: &str) -> Option<f64> {
    super::entry::parse_entry(text, super::entry::LENGTH).ok()
}

/// Read an angle typed at a command prompt, in radians. Same forms as
/// [`parse_angle`], with the same tolerance for a decimal comma.
pub fn parse_typed_angle(text: &str) -> Option<f64> {
    super::entry::parse_entry(text, super::entry::EntryKind::Angle).ok()
}

/// Read an angle typed in a box labelled in degrees, in degrees: a plain
/// number stays degrees whatever the drawing's angle unit, arithmetic works
/// (`=90/2`), and an angle unit name converts (`50g`).
pub fn parse_typed_degrees(text: &str) -> Option<f64> {
    super::entry::parse_entry(text, super::entry::EntryKind::Scalar)
        .ok()
        .or_else(|| parse_typed_angle(text).map(f64::to_degrees))
        .filter(|value| value.is_finite())
}

// ── Directions ─────────────────────────────────────────────────────────────
//
// A direction is not an angular size. Which way something points is measured
// from ANGBASE and runs the way ANGDIR says, while how wide an arc opens is
// the same number whatever zero the drawing counts from. Only directions go
// through the pair below; `format_angle` and `parse_angle` stay for sizes.

/// Write a world direction the way this drawing counts directions.
pub fn format_direction(world_rad: f64) -> String {
    let ctx = unit_context();
    let relative = world_rad - ctx.angbase;
    let shown = if ctx.angdir_cw { -relative } else { relative };
    format_angle(shown.rem_euclid(std::f64::consts::TAU))
}

/// Read a direction written the way this drawing counts them, as a world
/// angle. A top-level comma is refused, as in [`parse_length`].
pub fn parse_direction(text: &str) -> Option<f64> {
    super::entry::parse_entry_without_comma(text, super::entry::EntryKind::Direction).ok()
}

/// A typed direction angle, in radians, as a world angle: ANGDIR decides the
/// sense, ANGBASE the zero.
pub(super) fn direction_from_typed(typed: f64) -> f64 {
    let ctx = unit_context();
    let relative = if ctx.angdir_cw { -typed } else { typed };
    relative + ctx.angbase
}

/// Read a direction typed at a command prompt, accepting a decimal comma.
pub fn parse_typed_direction(text: &str) -> Option<f64> {
    super::entry::parse_entry(text, super::entry::EntryKind::Direction).ok()
}

/// Read a count typed at a command prompt: a whole number, not negative.
/// Arithmetic works (`2*4`); a unit name or a fraction does not.
pub fn parse_typed_count(text: &str) -> Option<u64> {
    super::entry::parse_entry(text, super::entry::EntryKind::Count)
        .ok()
        .filter(|n| *n >= 0.0)
        .map(|n| n as u64)
}

/// Two interior triangles covering a quad (flat list, 6 vertices) — the
/// click-anywhere pick surface for frame-like entities (image, OLE frame,
/// underlay, wipeout). Corners in ring order.
pub fn quad_pick_tris(c: &[[f64; 3]; 4]) -> Vec<[f64; 3]> {
    vec![c[0], c[1], c[2], c[0], c[2], c[3]]
}

pub fn square_grip(id: usize, world: glam::DVec3) -> GripDef {
    GripDef {
        id,
        world,
        is_midpoint: false,
        shape: GripShape::Square,
        dir: None,
        axis: None,
    }
}

/// Centre / translate grip — same square marker as a vertex grip but
/// flagged as a "whole-object move" handle for the grip-edit code.
pub fn center_grip(id: usize, world: glam::DVec3) -> GripDef {
    GripDef {
        id,
        world,
        is_midpoint: true,
        shape: GripShape::Square,
        dir: None,
        axis: None,
    }
}

/// Circle grip — a round handle, flagged as a whole-object move. Used for
/// special anchors like a hatch's pattern origin.
pub fn circle_grip(id: usize, world: glam::DVec3) -> GripDef {
    GripDef {
        id,
        world,
        is_midpoint: true,
        shape: GripShape::Circle,
        dir: None,
        axis: None,
    }
}

/// Round grip that edits one vertex.
pub fn round_grip(id: usize, world: glam::DVec3) -> GripDef {
    GripDef {
        id,
        world,
        is_midpoint: false,
        shape: GripShape::Circle,
        dir: None,
        axis: None,
    }
}

/// Screen-offset down-arrow that opens a choice menu for an entity.
pub fn dropdown_grip(id: usize, world: glam::DVec3) -> GripDef {
    GripDef {
        id,
        world,
        is_midpoint: false,
        shape: GripShape::Dropdown,
        dir: None,
        axis: None,
    }
}

/// Mid-segment stretch grip oriented along `dir` (the segment's in-plane
/// world-XY direction). Drawn as a small rectangle elongated along the
/// segment so the affordance reads as "stretch perpendicular".
pub fn rectangle_grip(id: usize, world: glam::DVec3, dir: [f32; 2]) -> GripDef {
    GripDef {
        id,
        world,
        is_midpoint: true,
        shape: GripShape::Rectangle,
        dir: Some(glam::DVec3::new(dir[0] as f64, dir[1] as f64, 0.0)),
        axis: None,
    }
}

#[allow(dead_code)]
pub fn triangle_grip(id: usize, world: glam::DVec3) -> GripDef {
    GripDef {
        id,
        world,
        is_midpoint: false,
        shape: GripShape::Triangle,
        dir: None,
        axis: None,
    }
}

/// Triangle grip pointing along a world-space direction.
pub fn oriented_triangle_grip(id: usize, world: glam::DVec3, dir: glam::DVec3) -> GripDef {
    GripDef {
        id,
        world,
        is_midpoint: false,
        shape: GripShape::Triangle,
        dir: Some(dir),
        axis: None,
    }
}

/// Editable ANGLE row: displays via AUNITS/AUPREC. Angle rows used the
/// LINEAR formatter, so LUNITS=Architectural showed a block rotation as
/// feet-and-inches and the string wouldn't parse back (#297). Value in
/// DEGREES, matching every angle call site.
pub fn edit_angle_prop(label: &str, field: &'static str, value_deg: f64) -> Property {
    Property {
        label: label.into(),
        field,
        value: PropValue::EditNumber(format_angle(value_deg.to_radians()), PropKind::Angle),
    }
}

pub fn edit_prop(label: &str, field: &'static str, value: f64) -> Property {
    Property {
        label: label.into(),
        field,
        value: PropValue::EditNumber(format_length(value), PropKind::Length),
    }
}

/// Editable factor (a scale, a width factor, a number of turns), read back with
/// `PropKind::Factor`: a plain decimal at the drawing's linear precision, since
/// the factor reader takes no feet, inches or fractions.
pub fn edit_factor_prop(label: &str, field: &'static str, value: f64) -> Property {
    Property {
        label: label.into(),
        field,
        value: PropValue::EditNumber(format_decimal(value), PropKind::Factor),
    }
}

/// Editable dimensionless value independent of drawing units.
pub fn edit_scalar_prop(label: &str, field: &'static str, value: f64) -> Property {
    let value = if value == 0.0 { 0.0 } else { value };
    Property {
        label: label.into(),
        field,
        value: PropValue::EditNumber(value.to_string(), PropKind::Factor),
    }
}

/// Standard lineweight choices shared by entity-specific Properties rows.
pub fn lineweight_options() -> Vec<String> {
    let mut options = vec![
        "ByLayer".to_string(),
        "ByBlock".to_string(),
        "Default".to_string(),
    ];
    for value in [
        0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158,
        200, 211,
    ] {
        options.push(format!("{:.2} mm", value as f64 / 100.0));
    }
    options
}

/// DIMLWD/DIMLWE lineweight value displayed by a Properties dropdown.
pub fn lineweight_label(value: i16) -> String {
    match value {
        -1 => "ByLayer".to_string(),
        -2 => "ByBlock".to_string(),
        -3 => "Default".to_string(),
        value if value >= 0 => format!("{:.2} mm", value as f64 / 100.0),
        _ => "Default".to_string(),
    }
}

pub fn ro_prop(label: &str, field: &'static str, value: impl Into<String>) -> Property {
    Property {
        label: label.into(),
        field,
        value: PropValue::ReadOnly(value.into()),
    }
}

/// A numeric row that is an editable box when `editable`, otherwise a grayed
/// read-only value using the same length formatting. Used where a field's
/// editability depends on entity state (e.g. a text point that is only live for
/// certain justifications, or an MText column dimension).
pub fn num_prop(label: &str, field: &'static str, value: f64, editable: bool) -> Property {
    if editable {
        edit_prop(label, field, value)
    } else {
        ro_prop(label, field, format_length(value))
    }
}

/// Height row for a text or attribute entity. When its text style fixes a
/// non-zero height, the row is read-only with a tooltip explaining how to make
/// it editable (set the style height to 0 in STYLE or choose another style).
pub fn text_height_prop(
    label: &str,
    field: &'static str,
    height: f64,
    style: &str,
    editable_when_unfixed: bool,
) -> Property {
    if style_fixed_height(style).is_some() {
        let style_name = style.trim();
        let tooltip = if style_name.is_empty() {
            crate::t!(
                "Height is fixed by the text style. Set the style height to 0 in STYLE or choose another style to edit."
            )
            .into_owned()
        } else {
            crate::tf!(
                "Height is fixed by text style \"{style}\". Set the style height to 0 in STYLE or choose another style to edit.",
                style = style_name
            )
            .into_owned()
        };
        Property {
            label: label.into(),
            field,
            value: PropValue::ReadOnlyWithTooltip {
                value: format_length(height),
                tooltip,
            },
        }
    } else {
        num_prop(label, field, height, editable_when_unfixed)
    }
}

/// A ◀ / ▶ index navigator row (e.g. a polyline's Current Vertex). `display` is
/// the label shown between the arrows (e.g. "2 / 7").
pub fn stepper_prop(label: &str, field: &'static str, display: impl Into<String>) -> Property {
    Property {
        label: label.into(),
        field,
        value: PropValue::Stepper {
            field,
            display: display.into(),
        },
    }
}

/// What a value typed in a Properties row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropKind {
    /// A length or coordinate: unit names work, in the drawing's unit.
    Length,
    /// An angle: in the drawing's angle unit unless the text names one.
    Angle,
    /// A number with no unit (a scale, a ratio, an area): arithmetic only.
    Factor,
}

impl PropKind {
    /// The typed-entry kind that reads a row of this kind.
    pub fn entry_kind(self) -> super::entry::EntryKind {
        match self {
            PropKind::Length => super::entry::LENGTH,
            PropKind::Angle => super::entry::EntryKind::Angle,
            PropKind::Factor => super::entry::EntryKind::Scalar,
        }
    }
}

/// A value typed in a Properties row, read with the row's kind. An angle
/// comes back in degrees, as the rows hold it.
pub fn parse_prop(value: &str, kind: PropKind) -> Option<f64> {
    match kind {
        PropKind::Length => parse_typed_length(value),
        PropKind::Angle => parse_typed_angle(value).map(f64::to_degrees),
        PropKind::Factor => super::entry::parse_entry(value, super::entry::EntryKind::Scalar).ok(),
    }
}

/// A number as the Properties panel shows it, whatever its row: a length in
/// the LUNITS form or an angle in the AUNITS form, in degrees. FILTER and
/// QSELECT compare shown values with it. A typed value reads with its row's
/// kind instead ([`parse_prop`]).
pub fn parse_shown_number(value: &str) -> Option<f64> {
    let t = value.trim();
    t.parse::<f64>()
        .ok()
        .or_else(|| parse_length(t))
        .or_else(|| parse_angle_deg(t))
        .filter(|value| typed_value_in_range(*value))
}

/// Parse an angle string the panel displayed via AUNITS back to DEGREES:
/// "30", "30°"/"30d", DMS "30°15'20.5\"", grads "33.33g", radians "0.52r".
pub fn parse_angle_deg(value: &str) -> Option<f64> {
    parse_angle_deg_unbounded(value).filter(|value| typed_value_in_range(*value))
}

fn parse_angle_deg_unbounded(value: &str) -> Option<f64> {
    let s = value.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(v) = s.parse::<f64>() {
        return Some(v);
    }
    let lower = s.to_ascii_lowercase();
    if let Some(num) = lower.strip_suffix('g') {
        return num.trim().parse::<f64>().ok().map(|g| g * 0.9);
    }
    if let Some(num) = lower.strip_suffix('r') {
        return num.trim().parse::<f64>().ok().map(f64::to_degrees);
    }
    // Degrees with optional DMS parts: [-]D(°|d)[M'[S"]]
    let mut rest = s;
    let neg = rest.starts_with('-');
    if neg {
        rest = &rest[1..];
    }
    let i = rest.find(['°', 'd', 'D'])?;
    let d: f64 = rest[..i].trim().parse().ok()?;
    let mut total = d;
    let tail = rest[i..].trim_start_matches(['°', 'd', 'D']).trim();
    if !tail.is_empty() {
        let (mpart, spart) = match tail.find('\'') {
            Some(j) => (&tail[..j], &tail[j + 1..]),
            None => (tail, ""),
        };
        if !mpart.trim().is_empty() {
            total += mpart.trim().parse::<f64>().ok()? / 60.0;
        }
        let sp = spart.trim().trim_end_matches('"').trim();
        if !sp.is_empty() {
            total += sp.parse::<f64>().ok()? / 3600.0;
        }
    }
    Some(if neg { -total } else { total })
}

/// Bulge → arc geometry for a polyline segment, from the kernel.
///
/// Re-exported rather than imported at each call site so the twelve modules
/// that already reach for `entities::common::BulgeArc` keep working, and so
/// there is one obvious place to see that the maths moved out.
pub use ocs_geom::geom2d::BulgeArc;

/// Convert a 2D BulgeArc into a 3D TangentGeom::Arc with its world center,
/// plane axes, radius, and counter-clockwise start/end sweep angles.
pub fn bulge_arc_to_tangent(
    arc: &BulgeArc,
    to_wcs: &dyn Fn(f64, f64) -> (f64, f64, f64),
    normal: (f64, f64, f64),
) -> crate::display::wire_model::TangentGeom {
    let (cwx, cwy, cwz) = to_wcs(arc.center[0], arc.center[1]);
    let (ax, ay) = crate::entities::transform::ocs_axes(normal);
    let (sa, ea) = if arc.sweep >= 0.0 {
        (arc.start_angle, arc.end_angle)
    } else {
        (arc.end_angle, arc.start_angle)
    };
    crate::display::wire_model::TangentGeom::Arc {
        center: [cwx, cwy, cwz],
        axis_x: [ax.0, ax.1, ax.2],
        axis_y: [ay.0, ay.1, ay.2],
        radius: arc.radius,
        start_angle: sa,
        end_angle: ea,
    }
}

/// Triangulate the solid bands a `wide_fills` returns into the flat WCS f64
/// triangle list `RenderEntity::pick_tris` carries, so a wide polyline is
/// selectable across the band it draws and not just along its centreline.
///
/// `origin` and `fills` are that function's own pair: 2-D offsets from the
/// first vertex, which is the exact frame the band's `HatchModel` renders in
/// (`world_origin` + boundary, no elevation). Building the pick geometry from
/// the same numbers keeps hit-testing on whatever the fill actually drew.
///
/// An arc band is an annular sector — concave on its inner edge — so this ear
/// clips rather than fans.
/// Directly triangulates a band polygon (either a 4-vertex straight trapezoid or
/// a 2m-vertex annular sector quad strip) into non-overlapping triangles.
/// Falls back to `triangulate_planar` if the vertex count is odd or less than 4.
pub fn triangulate_band_ring(ring: &[[f64; 3]]) -> Vec<[f64; 3]> {
    let n = ring.len();
    if n >= 4 && n.is_multiple_of(2) {
        let m = n / 2;
        let mut tris = Vec::with_capacity((m - 1) * 6);
        for j in 0..m - 1 {
            let p0 = ring[j];
            let p1 = ring[j + 1];
            let p2 = ring[2 * m - 2 - j];
            let p3 = ring[2 * m - 1 - j];
            tris.push(p0);
            tris.push(p1);
            tris.push(p2);
            tris.push(p0);
            tris.push(p2);
            tris.push(p3);
        }
        tris
    } else {
        crate::entities::mesh::triangulate_planar(ring)
    }
}

pub fn wide_band_tris(origin: [f64; 2], fills: &[Vec<[f32; 2]>]) -> Vec<[f64; 3]> {
    if fills.is_empty() {
        return Vec::new();
    }
    let mut total_verts = 0;
    for poly in fills {
        let n = poly.len();
        if n >= 4 && n % 2 == 0 {
            total_verts += (n / 2 - 1) * 6;
        }
    }
    let mut out = Vec::with_capacity(total_verts);
    let ox = origin[0];
    let oy = origin[1];
    for poly in fills {
        let n = poly.len();
        if n >= 4 && n % 2 == 0 {
            let m = n / 2;
            for j in 0..m - 1 {
                let v0 = poly[j];
                let v1 = poly[j + 1];
                let v2 = poly[2 * m - 2 - j];
                let v3 = poly[2 * m - 1 - j];
                let p0 = [ox + v0[0] as f64, oy + v0[1] as f64, 0.0];
                let p1 = [ox + v1[0] as f64, oy + v1[1] as f64, 0.0];
                let p2 = [ox + v2[0] as f64, oy + v2[1] as f64, 0.0];
                let p3 = [ox + v3[0] as f64, oy + v3[1] as f64, 0.0];
                out.push(p0);
                out.push(p1);
                out.push(p2);
                out.push(p0);
                out.push(p2);
                out.push(p3);
            }
        } else {
            let ring: Vec<[f64; 3]> = poly
                .iter()
                .map(|&[x, y]| [ox + x as f64, oy + y as f64, 0.0])
                .collect();
            out.extend(crate::entities::mesh::triangulate_planar(&ring));
        }
    }
    out
}

/// Extrude a wide-polyline band (from `wide_fills`) into a solid tube for a DXF
/// thickness (code 39): a vertical wall between every band-boundary point and
/// its `thickness`-along-`normal` copy, plus triangulated bottom and top caps.
/// Returns `(fill_tris, edge_lines)` as flat WCS f64 lists — the caller wraps
/// them in a `RenderEntity` (object = `Lines(edge_lines)`, `fill_tris`, and
/// `pick_tris = fill_tris`). Shared by LwPolyline and Polyline2D so both wide
/// polyline kinds extrude the same solid instead of just their centre-line.
///
/// `polyline_segment_fill` emits each band loop as the outer boundary forward
/// then the inner boundary back, so its two transition edges (`half-1 → half`
/// and `n-1 → 0`) are radial cap ends inside the band — no wall is drawn there.
pub fn thick_band_tube(
    origin: [f64; 2],
    fills: &[Vec<[f32; 2]>],
    thickness: f64,
    normal: (f64, f64, f64),
    to_wcs: &dyn Fn(f64, f64) -> (f64, f64, f64),
) -> (Vec<[f64; 3]>, Vec<[f64; 3]>) {
    let (nx, ny, nz) = normal;
    let t = thickness;
    let off = |p: [f64; 3]| -> [f64; 3] { [p[0] + t * nx, p[1] + t * ny, p[2] + t * nz] };
    let push_seg = |lines: &mut Vec<[f64; 3]>, a: [f64; 3], b: [f64; 3]| {
        lines.push(a);
        lines.push(b);
        lines.push([f64::NAN; 3]);
    };
    let mut lines: Vec<[f64; 3]> = Vec::new();
    let mut fill_tris: Vec<[f64; 3]> = Vec::new();
    for poly in fills {
        let n = poly.len();
        if n < 4 {
            continue;
        }
        let half = n / 2;
        let bot: Vec<[f64; 3]> = poly
            .iter()
            .map(|&[x, y]| {
                let (wx, wy, wz) = to_wcs(origin[0] + x as f64, origin[1] + y as f64);
                [wx, wy, wz]
            })
            .collect();
        let top: Vec<[f64; 3]> = bot.iter().map(|&p| off(p)).collect();
        for k in 0..n {
            push_seg(&mut lines, bot[k], top[k]);
            if k == half - 1 || k == n - 1 {
                continue;
            }
            let kn = (k + 1) % n;
            push_seg(&mut lines, bot[k], bot[kn]);
            push_seg(&mut lines, top[k], top[kn]);
            fill_tris.extend_from_slice(&[bot[k], bot[kn], top[kn], bot[k], top[kn], top[k]]);
        }
        fill_tris.extend(triangulate_band_ring(&bot));
        fill_tris.extend(triangulate_band_ring(&top));
    }
    (fill_tris, lines)
}

/// Build a continuous WCS point list and full width for a tapered polyline.
pub fn tapered_band_points(
    verts: &[([f64; 2], f64, f64, f64)],
    is_closed: bool,
    to_wcs: &dyn Fn(f64, f64) -> (f64, f64, f64),
) -> (Vec<[f64; 3]>, Vec<f32>) {
    let n = verts.len();
    let seg_count = if is_closed { n } else { n.saturating_sub(1) };
    let mut pts: Vec<[f64; 3]> = Vec::with_capacity(seg_count + 1);
    let mut widths: Vec<f32> = Vec::with_capacity(seg_count + 1);
    let mut push = |xy: Option<(f64, f64)>, w: f32| {
        // `None` is the NaN separator that breaks the band.
        pts.push(xy.map_or([f64::NAN; 3], |(x, y)| to_wcs(x, y).into()));
        widths.push(w);
    };
    let mut prev_end_width: Option<f64> = None;
    for i in 0..seg_count {
        let (p0, bulge, sw0, ew0) = verts[i];
        let (p1, _, _, _) = verts[(i + 1) % n];
        match prev_end_width {
            None => push(Some((p0[0], p0[1])), sw0 as f32),
            // A segment starting at another width than the last one ended
            // steps there: break the band and restart it (#1628).
            Some(prev) if (prev - sw0).abs() > 1e-9 => {
                push(None, 0.0);
                push(Some((p0[0], p0[1])), sw0 as f32);
            }
            Some(_) => {}
        }
        prev_end_width = Some(ew0);
        if bulge.abs() < 1e-9 {
            push(Some((p1[0], p1[1])), ew0 as f32);
        } else if let Some(arc) = BulgeArc::from_bulge(p0, p1, bulge) {
            let samples = arc.tessellate_angle(ocs_geom::tessellation::DEFAULT_ANGLE);
            let segments = samples.len().saturating_sub(1).max(1);
            for (index, s) in samples.into_iter().enumerate().skip(1) {
                let t = index as f64 / segments as f64;
                push(Some((s[0], s[1])), (sw0 + (ew0 - sw0) * t) as f32);
            }
        }
    }
    (pts, widths)
}

pub struct WideBandOutline {
    pub points: Vec<[f64; 3]>,
    pub stations: Vec<f32>,
    pub point_segments: Vec<i32>,
    pub station_pieces: Vec<PatternStationPiece>,
    pub source_length: f32,
}

/// Builds the boundary of a variable-width band through the kernel.
pub fn wide_band_outline(
    verts: &[([f64; 2], f64, f64, f64)],
    is_closed: bool,
    restart_per_segment: bool,
    to_wcs: &dyn Fn(f64, f64) -> (f64, f64, f64),
) -> WideBandOutline {
    let source = ocs_geom::geom2d::Polyline {
        vertices: verts
            .iter()
            .map(|(position, bulge, _, _)| ocs_geom::geom2d::PolylineVertex {
                position: *position,
                bulge: *bulge,
            })
            .collect(),
        closed: is_closed,
    };
    let segment_count = if is_closed {
        verts.len()
    } else {
        verts.len().saturating_sub(1)
    };
    let widths: Vec<[f64; 2]> = verts
        .iter()
        .take(segment_count)
        .map(|(_, _, start, end)| [*start, *end])
        .collect();
    let boundary = ocs_geom::geom2d::polyline_band_boundary(
        &source,
        &widths,
        ocs_geom::tessellation::DEFAULT_ANGLE,
    );
    let mut points = Vec::new();
    let mut stations = Vec::new();
    let mut point_segments = Vec::new();
    for edge in boundary.edges {
        if !points.is_empty() {
            points.push([f64::NAN; 3]);
            stations.push(0.0);
            point_segments.push(-1);
        }
        points.extend(edge.points.into_iter().map(|point| {
            let (x, y, z) = to_wcs(point[0], point[1]);
            [x, y, z]
        }));
        stations.extend(
            if restart_per_segment {
                edge.segment_distances
            } else {
                edge.source_distances
            }
            .map(|distance| distance as f32),
        );
        point_segments.extend([edge.source_segment as i32; 2]);
    }
    let station_pieces = boundary
        .station_pieces
        .into_iter()
        .map(|piece| {
            let start = to_wcs(piece.points[0][0], piece.points[0][1]);
            let end = to_wcs(piece.points[1][0], piece.points[1][1]);
            PatternStationPiece {
                source_segment: piece.source_segment as u32,
                source_distances: piece.source_distances.map(|distance| distance as f32),
                segment_distances: piece.segment_distances.map(|distance| distance as f32),
                vector: [
                    (end.0 - start.0) as f32,
                    (end.1 - start.1) as f32,
                    (end.2 - start.2) as f32,
                ],
            }
        })
        .collect();
    WideBandOutline {
        points,
        stations,
        point_segments,
        station_pieces,
        source_length: boundary.source_length as f32,
    }
}

pub fn extrude_wide_band_outline(
    outline: WideBandOutline,
    extrusion: [f64; 3],
) -> WideBandOutline {
    let base_points = outline.points;
    let base_stations = outline.stations;
    let base_segments = outline.point_segments;
    let mut points = base_points.clone();
    let mut stations = base_stations.clone();
    let mut point_segments = base_segments.clone();
    points.push([f64::NAN; 3]);
    stations.push(0.0);
    point_segments.push(-1);
    points.extend(base_points.iter().map(|point| {
        if point[0].is_finite() {
            [
                point[0] + extrusion[0],
                point[1] + extrusion[1],
                point[2] + extrusion[2],
            ]
        } else {
            *point
        }
    }));
    stations.extend_from_slice(&base_stations);
    point_segments.extend_from_slice(&base_segments);

    let mut emitted = HashSet::new();
    for ((&point, &station), &segment) in base_points.iter().zip(&base_stations).zip(&base_segments)
    {
        if !point[0].is_finite() {
            continue;
        }
        let key = (point.map(f64::to_bits), station.to_bits(), segment);
        if !emitted.insert(key) {
            continue;
        }
        points.push([f64::NAN; 3]);
        stations.push(0.0);
        point_segments.push(-1);
        points.push(point);
        points.push([
            point[0] + extrusion[0],
            point[1] + extrusion[1],
            point[2] + extrusion[2],
        ]);
        stations.push(station);
        stations.push(station);
        point_segments.extend([segment; 2]);
    }
    WideBandOutline {
        points,
        stations,
        point_segments,
        station_pieces: outline.station_pieces,
        source_length: outline.source_length,
    }
}

/// One wide-polyline segment as `polyline_segment_fill` takes it:
/// `(p0, p1, hw0, hw1, bulge)`.
pub type WideSegment = ([f32; 2], [f32; 2], f32, f32, f32);

/// Mitre the bands of consecutive straight segments of the same width:
/// both corners where they meet move to the joint's bisector, so the outer
/// side has no notch and the inner side no overlap. `bands[k]` is the
/// `polyline_segment_fill` quad of `segments[k]`; `closed` also joins the
/// last segment to the first. Turns sharper than the wire shaders' mitre
/// limit keep their butt ends.
pub fn mitre_wide_joins(
    bands: &mut [Vec<[f32; 2]>],
    segments: &[WideSegment],
    closed: bool,
) {
    let n = segments.len().min(bands.len());
    let joins = if closed { n } else { n.saturating_sub(1) };
    for i in 0..joins {
        let next = (i + 1) % n;
        let (a0, a1, _, h, a_bulge) = segments[i];
        let (b0, b1, b_h, _, b_bulge) = segments[next];
        if a_bulge.abs() > 1e-9 || b_bulge.abs() > 1e-9 || h < 1e-6 {
            continue;
        }
        if bands[i].len() != 4
            || bands[next].len() != 4
            || (b_h - h).abs() > 1e-4 * h.max(1.0)
            || (a1[0] - b0[0]).abs() > 1e-4
            || (a1[1] - b0[1]).abs() > 1e-4
        {
            continue;
        }
        let unit = |p: [f32; 2], q: [f32; 2]| {
            let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
            let len = (dx * dx + dy * dy).sqrt();
            (len > 1e-9).then(|| [dx / len, dy / len])
        };
        let (Some(d0), Some(d1)) = (unit(a0, a1), unit(b0, b1)) else {
            continue;
        };
        let cos = d0[0] * d1[0] + d0[1] * d1[1];
        let sin = d0[0] * d1[1] - d0[1] * d1[0];
        if sin.abs() < 1e-6 || 1.0 + cos < 1e-6 {
            continue;
        }
        let half_turn = (sin / (1.0 + cos)).abs() as f64;
        if half_turn > MITER_LIMIT {
            continue;
        }
        // Left normals; their sum over (1 + cos) reaches the bisector.
        let k = h / (1.0 + cos);
        let m = [k * (-d0[1] - d1[1]), k * (d0[0] + d1[0])];
        let left = [a1[0] + m[0], a1[1] + m[1]];
        let right = [a1[0] - m[0], a1[1] - m[1]];
        bands[i][1] = left;
        bands[i][2] = right;
        bands[next][0] = left;
        bands[next][3] = right;
    }
}

/// The bands a wide line covers, one for each of its straight segments, mitred where two
/// meet, with the number of the point that the segment starts from. A point that is not
/// finite parts the line. `half` is half its width at a point.
pub fn wide_line_bands(
    points: &[[f32; 2]],
    half: impl Fn(usize) -> f32,
) -> Vec<(usize, Vec<[f32; 2]>)> {
    let mut segments: Vec<WideSegment> = Vec::new();
    let mut starts = Vec::new();
    let mut bands = Vec::new();
    for (i, ends) in points.windows(2).enumerate() {
        if !ends.iter().flatten().all(|v| v.is_finite()) {
            continue;
        }
        let segment = (ends[0], ends[1], half(i), half(i + 1), 0.0);
        if let Some(band) = polyline_segment_fill(segment.0, segment.1, segment.2, segment.3, 0.0) {
            segments.push(segment);
            starts.push(i);
            bands.push(band);
        }
    }
    let closed = segments.len() > 2;
    mitre_wide_joins(&mut bands, &segments, closed);
    starts.into_iter().zip(bands).collect()
}

/// Compute the filled boundary polygon for one polyline segment.
/// For straight segments: a rectangle/trapezoid.
/// For arc segments: an arc band (outer arc + reversed inner arc).
/// Returns `None` if the segment is degenerate.
pub fn polyline_segment_fill(
    p0: [f32; 2],
    p1: [f32; 2],
    hw0: f32,
    hw1: f32,
    bulge: f32,
) -> Option<Vec<[f32; 2]>> {
    if bulge.abs() < 1e-9 {
        // Straight segment — rectangle or trapezoid
        let dx = p1[0] - p0[0];
        let dy = p1[1] - p0[1];
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-9 {
            return None;
        }
        let nx = -dy / len;
        let ny = dx / len;
        Some(vec![
            [p0[0] + hw0 * nx, p0[1] + hw0 * ny],
            [p1[0] + hw1 * nx, p1[1] + hw1 * ny],
            [p1[0] - hw1 * nx, p1[1] - hw1 * ny],
            [p0[0] - hw0 * nx, p0[1] - hw0 * ny],
        ])
    } else {
        // Arc segment — arc band polygon.
        // Center math matches `bulge_to_arc` in modules/home/modify/explode.rs:
        //   r = chord * (1 + b²) / (4·|b|)
        //   d = r * (1 - b²) / (1 + b²)   (signed: negative ⇒ major arc, center
        //                                  flips to the opposite side of chord)
        //   center = midpoint + sign(b) · d · left_perp(chord)
        let b = bulge as f64;
        let b2 = b * b;
        let dx = (p1[0] - p0[0]) as f64;
        let dy = (p1[1] - p0[1]) as f64;
        let chord_len = (dx * dx + dy * dy).sqrt();
        if chord_len < 1e-9 || b.abs() < 1e-12 {
            return None;
        }
        let r = chord_len * (1.0 + b2) / (4.0 * b.abs());
        let d_perp = r * (1.0 - b2) / (1.0 + b2);
        let mx = ((p0[0] + p1[0]) * 0.5) as f64;
        let my = ((p0[1] + p1[1]) * 0.5) as f64;
        let perp_x = -dy / chord_len;
        let perp_y = dx / chord_len;
        let sign = b.signum();
        let cx = (mx + sign * d_perp * perp_x) as f32;
        let cy = (my + sign * d_perp * perp_y) as f32;
        let a0 = (p0[1] - cy).atan2(p0[0] - cx);
        let a1 = (p1[1] - cy).atan2(p1[0] - cx);
        let (sa, mut ea) = if bulge > 0.0 { (a0, a1) } else { (a1, a0) };
        if ea < sa {
            ea += std::f32::consts::TAU;
        }
        let span = ea - sa;
        let segs = ((span.abs() / std::f32::consts::TAU) * 24.0)
            .ceil()
            .max(4.0) as u32;
        let r = r as f32;
        let r_outer = |t: f32| r + (hw0 + (hw1 - hw0) * t);
        let r_inner = |t: f32| (r - (hw0 + (hw1 - hw0) * t)).max(0.0);
        let segs_u = segs as usize;
        let mut boundary = vec![[0.0_f32; 2]; (segs_u + 1) * 2];
        let inv = 1.0 / segs as f32;
        for j in 0..=segs_u {
            let t = j as f32 * inv;
            let ang = sa + span * t;
            let (sin, cos) = ang.sin_cos();
            let ro = r_outer(t);
            let ri = r_inner(t);
            boundary[j] = [cx + ro * cos, cy + ro * sin];
            boundary[2 * segs_u + 1 - j] = [cx + ri * cos, cy + ri * sin];
        }
        Some(boundary)
    }
}

/// The colours the Properties tab offers.
pub const COLORS: [&str; 9] = [
    "ByLayer", "ByBlock", "Red", "Yellow", "Green", "Cyan", "Blue", "Magenta", "White",
];

pub fn color_label(color: document::types::Color) -> String {
    use document::types::Color as C;
    match color {
        C::ByLayer => "ByLayer".into(),
        C::ByBlock => "ByBlock".into(),
        C::Index(n @ 1..=7) => COLORS[n as usize + 1].into(),
        C::Index(n) => format!("{n}"),
        C::Rgb { r, g, b } => format!("{r},{g},{b}"),
        C::None => "None".into(),
    }
}

pub fn parse_color(label: &str) -> Option<document::types::Color> {
    use document::types::Color as C;
    match COLORS
        .iter()
        .position(|c| c.eq_ignore_ascii_case(label.trim()))
    {
        Some(0) => Some(C::ByLayer),
        Some(1) => Some(C::ByBlock),
        Some(i) => Some(C::Index(i as u8 - 1)),
        None => label
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|n| (1..=255).contains(n))
            .map(C::Index),
    }
}

/// Largest |tan(turn/2)| a band joint is mitered at; sharper turns stay butt
/// ends instead of growing a long spike. Must match `MITER_LIMIT` in the wire
/// shaders, which decode the normalized value back.
pub const MITER_LIMIT: f64 = 8.0;

/// `raw` made fit to name a table entry (a block, layer, style or view):
/// characters [`valid_block_name`] refuses become `_`, the name is cut to
/// 255 characters, and `fallback` stands in when nothing is left. For names
/// that come from outside files.
pub fn sanitized_table_name(raw: &str, fallback: &str) -> String {
    let name: String = raw
        .trim()
        .chars()
        .map(|c| {
            if crate::entities::names::valid_block_name(c.encode_utf8(&mut [0; 4])) {
                c
            } else {
                '_'
            }
        })
        .take(255)
        .collect();
    crate::entities::names::validate_block_name(&name).unwrap_or_else(|_| fallback.to_string())
}

#[cfg(test)]
mod typed_range_tests {
    use super::*;

    #[test]
    fn non_finite_and_huge_typed_values_are_rejected() {
        for text in ["inf", "-inf", "nan", "1e400", "1e308"] {
            assert_eq!(parse_length(text), None, "length {text}");
            assert_eq!(parse_angle(text), None, "angle {text}");
            assert_eq!(parse_shown_number(text), None, "property {text}");
            assert_eq!(parse_angle_deg(text), None, "angle degrees {text}");
        }
        assert_eq!(parse_length("1e16"), None);
        assert_eq!(parse_length("1e15"), Some(1e15));
        // Feet and inch marks convert to the drawing's unit: the default
        // drawing (unitless, metric, decimal display) reads millimetres.
        assert_eq!(parse_length("-5'-6\""), Some(-66.0 * 25.4));
    }
}

#[cfg(test)]
mod length_format_tests {
    use super::*;

    /// DIMZIN 3 keeps the zero inches (`1'-0"`), so these tests show the
    /// carry; `dimzin_feet_inch_tests` covers the other DIMZIN values.
    fn with_units(lunits: i16, luprec: i16, value: f64) -> String {
        let mut ctx = unit_context();
        ctx.lunits = lunits;
        ctx.luprec = luprec;
        ctx.dimzin = 3;
        set_unit_context(ctx);
        format_length(value)
    }

    #[test]
    fn fractional_carries_a_rounded_up_fraction() {
        assert_eq!(with_units(5, 6, 5.99), "5 63/64");
        assert_eq!(with_units(5, 6, 5.995), "6");
        assert_eq!(with_units(5, 6, 0.995), "1");
        assert_eq!(with_units(5, 6, 11.999), "12");
        assert_eq!(with_units(5, 6, -5.995), "-6");
        assert_eq!(with_units(5, 6, 0.5), "0 1/2");
        assert_eq!(with_units(5, 6, 9.25), "9 1/4");
        assert_eq!(with_units(5, 6, 3.0e17), "300000000000000000");
    }

    #[test]
    fn architectural_carries_into_feet() {
        assert_eq!(with_units(4, 6, 11.99), "11 63/64\"");
        assert_eq!(with_units(4, 6, 0.5), "0 1/2\"");
        assert_eq!(with_units(4, 6, -9.25), "-9 1/4\"");
        assert_eq!(with_units(4, 6, 11.999), "1'-0\"");
        assert_eq!(with_units(4, 6, 23.999), "2'-0\"");
        assert_eq!(with_units(4, 6, 66.5), "5'-6 1/2\"");
        assert_eq!(with_units(4, 6, -11.999), "-1'-0\"");
    }

    #[test]
    fn engineering_carries_into_feet() {
        assert_eq!(with_units(3, 1, 11.94), "11.9\"");
        assert_eq!(with_units(3, 1, 0.5), "0.5\"");
        assert_eq!(with_units(3, 1, -9.25), "-9.3\"");
        assert_eq!(with_units(3, 1, 11.99), "1'-0.0\"");
        assert_eq!(with_units(3, 1, 23.99), "2'-0.0\"");
        assert_eq!(with_units(3, 2, 11.999), "1'-0.00\"");
        assert_eq!(with_units(3, 1, 66.5), "5'-6.5\"");
    }

    /// A decimal halfway between two shown values reads the way it was
    /// typed. The double nearest 1.005 lies a hair below it, so a length
    /// drawn as 1.005 read 1.00 at LUPREC 2 while its dimension text read
    /// 1.01.
    #[test]
    fn a_typed_decimal_tie_rounds_away_from_zero() {
        assert_eq!(with_units(2, 2, 1.005), "1.01");
        assert_eq!(with_units(2, 2, -1.005), "-1.01");
        assert_eq!(with_units(2, 2, 0.285), "0.29");
        for value in [1.005, 0.285, 8.575] {
            assert_eq!(
                with_units(2, 2, value),
                crate::entities::dimension::decimal_text(value, 2)
            );
        }
        assert_eq!(format_area(8.575), "8.58");
        // Values that are not ties keep their reading.
        assert_eq!(with_units(2, 2, 1.0049), "1.00");
        assert_eq!(with_units(2, 4, 1.005), "1.0050");
    }

    #[test]
    fn architectural_area_also_reads_in_square_feet() {
        with_units(4, 2, 0.0);
        assert_eq!(format_area(576.0), "576.00 sq in (4.00 sq ft)");
        assert_eq!(format_area_value(576.0), "576.00");
        with_units(2, 2, 0.0);
        assert_eq!(format_area(576.0), "576.00");
    }

    #[test]
    fn formatted_lengths_read_back() {
        for lunits in [3, 4, 5] {
            for value in [0.995f64, 5.995, 11.999, 23.999, 66.5, 9.25] {
                let shown = with_units(lunits, 4, value);
                let read = parse_length(&shown).unwrap_or_else(|| {
                    panic!("lunits {lunits} wrote {shown:?}, which does not read back")
                });
                assert!(
                    (read - value).abs() < 0.02,
                    "lunits {lunits}: {value} wrote {shown:?}, read back as {read}"
                );
            }
        }
    }

    /// LUPREC / AUPREC reach the formatters straight from the header, where
    /// `SETVAR` or a carried file can hold any `i16`. `format_area` already
    /// caps itself at 15; `format_length` and `format_angle` printed the raw
    /// count on every call, so precision 30_000 bloated each formatted value
    /// to ~30 KB on the properties hot path.
    #[test]
    fn huge_precision_cannot_bloat_formatting_output() {
        let original = unit_context();
        let length = with_units(2, 30_000, 12.3456);
        let mut ctx = unit_context();
        ctx.aunits = 0;
        ctx.auprec = 30_000;
        set_unit_context(ctx);
        let angle = format_angle(1.0);
        let area = format_area(12.3456);
        set_unit_context(original);
        assert!(
            length.len() < 64,
            "format_length produced {} chars",
            length.len()
        );
        assert!(
            angle.len() < 64,
            "format_angle produced {} chars",
            angle.len()
        );
        assert!(area.len() < 64, "format_area produced {} chars", area.len());
    }
}

#[cfg(test)]
mod angle_format_tests {
    use super::*;

    fn shown(aunits: i16, auprec: i16, degrees: f64) -> String {
        let mut ctx = unit_context();
        ctx.aunits = aunits;
        ctx.auprec = auprec;
        set_unit_context(ctx);
        format_angle(degrees.to_radians())
    }

    #[test]
    fn degrees_minutes_seconds_carry() {
        assert_eq!(shown(1, 0, 45.9999), "46d");
        assert_eq!(shown(1, 0, 0.99999), "1d");
        assert_eq!(shown(1, 2, 26.565051177), "26d34'");
        assert_eq!(shown(1, 2, 45.99999), "46d0'");
        assert_eq!(shown(1, 4, 45.5), "45d30'0\"");
        assert_eq!(shown(1, 6, 45.9999), "45d59'59.64\"");
    }

    /// An angle halfway between two values at AUPREC rounds away from zero,
    /// as the drawing's lengths and areas do: 22.5° at no decimals reads 23,
    /// not 22 beside a 2.5 length reading 3.
    #[test]
    fn decimal_angle_ties_round_away_from_zero() {
        assert_eq!(shown(0, 0, 22.5), "23");
        assert_eq!(shown(0, 0, -22.5), "-23");
        assert_eq!(shown(0, 1, 200.25), "200.3");
        // 20.25° is 22.5 grads.
        assert_eq!(shown(2, 0, 20.25), "23g");
        assert_eq!(shown(3, 1, 0.25f64.to_degrees()), "0.3r");
        assert_eq!(shown(3, 0, 2.5f64.to_degrees()), "3r");
        // Values that are not ties keep their reading.
        assert_eq!(shown(0, 0, 22.4), "22");
        assert_eq!(shown(0, 2, 26.565051177), "26.57");
    }

    #[test]
    fn surveyor_bearings_stay_inside_a_quadrant() {
        assert_eq!(shown(4, 0, 359.99999), "E");
        assert_eq!(shown(4, 0, 89.99999), "N");
        assert_eq!(shown(4, 0, 45.0), "N 45d E");
        assert_eq!(shown(4, 0, 180.0), "W");
        assert_ne!(shown(4, 8, 0.00001), "E");
        for prec in [0, 2] {
            for deg in [
                0.99999f64, 45.9999, 89.99999, 179.99999, 269.99999, 359.99999,
            ] {
                let text = shown(4, prec, deg);
                assert!(
                    !text.contains("90d"),
                    "prec {prec}: {deg} wrote {text:?}, a quarter turn inside a quadrant"
                );
            }
        }
    }

    #[test]
    fn formatted_angles_read_back() {
        for aunits in [0, 1, 4] {
            for prec in [0, 2] {
                for deg in [0.99999f64, 45.5, 45.9999, 89.99999, 200.25, 359.99999] {
                    let text = shown(aunits, prec, deg);
                    let read = parse_angle(&text).unwrap_or_else(|| {
                        panic!(
                            "aunits {aunits} prec {prec} wrote {text:?}, which does not read back"
                        )
                    });
                    let delta = (read.to_degrees().rem_euclid(360.0) - deg.rem_euclid(360.0))
                        .rem_euclid(360.0);
                    let delta = delta.min(360.0 - delta);
                    assert!(
                        delta < 1.0,
                        "aunits {aunits} prec {prec}: {deg} wrote {text:?}, read back as {}",
                        read.to_degrees()
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod negative_zero_format_tests {
    use super::*;

    /// What ROTATE leaves in X when it turns the point (0, 10) by 180°.
    const ROTATION_NOISE: f64 = -1.2246467991473533e-15;

    fn length(lunits: i16, luprec: i16, value: f64) -> String {
        let mut ctx = unit_context();
        ctx.lunits = lunits;
        ctx.luprec = luprec;
        set_unit_context(ctx);
        format_length(value)
    }

    fn angle(aunits: i16, auprec: i16, value_rad: f64) -> String {
        let mut ctx = unit_context();
        ctx.aunits = aunits;
        ctx.auprec = auprec;
        set_unit_context(ctx);
        format_angle(value_rad)
    }

    /// A length that rounds to zero reads as zero in every format, instead of
    /// `-0.0000` in Properties after a rotation leaves float noise behind.
    #[test]
    fn a_length_that_rounds_to_zero_has_no_sign() {
        assert_eq!(length(2, 4, ROTATION_NOISE), "0.0000");
        assert_eq!(length(3, 4, ROTATION_NOISE), "0.0000\"");
        assert_eq!(length(4, 4, ROTATION_NOISE), "0\"");
        assert_eq!(length(5, 4, ROTATION_NOISE), "0");
    }

    #[test]
    fn an_angle_that_rounds_to_zero_has_no_sign() {
        assert_eq!(angle(0, 0, ROTATION_NOISE), "0");
        assert_eq!(angle(1, 0, ROTATION_NOISE), "0d");
        assert_eq!(angle(2, 0, ROTATION_NOISE), "0g");
        assert_eq!(angle(3, 2, ROTATION_NOISE), "0.00r");
    }

    /// Values that still show a digit keep their sign.
    #[test]
    fn a_visible_negative_keeps_its_sign() {
        assert_eq!(length(2, 4, -2.5), "-2.5000");
        assert_eq!(length(2, 0, -0.6), "-1");
        assert_eq!(angle(0, 0, -45f64.to_radians()), "-45");
        assert_eq!(angle(1, 5, -0.0001f64.to_radians()), "-0d0'0.4\"");
    }

    #[test]
    fn a_negative_infinite_value_keeps_its_sign() {
        assert_eq!(length(2, 4, f64::NEG_INFINITY), "-inf");
        assert_eq!(angle(0, 0, f64::NEG_INFINITY), "-inf");
    }
}

/// An Enabled / Disabled list row (a polyline's linetype generation), as the
/// reference shows it.
pub fn enabled_choice(on: bool) -> crate::entities::object::PropValue {
    crate::entities::object::PropValue::Choice {
        selected: if on {
            crate::t!("Enabled")
        } else {
            crate::t!("Disabled")
        }
        .into_owned(),
        options: vec![
            crate::t!("Enabled").into_owned(),
            crate::t!("Disabled").into_owned(),
        ],
    }
}

/// Reads an Enabled / Disabled (or true / false) choice back.
pub fn enabled_value(value: &str) -> bool {
    value == "true"
        || value.eq_ignore_ascii_case("enabled")
        || value == crate::t!("Enabled").as_ref()
}

/// The folder of the drawing `doc` was read from, where resources stored
/// relative to it are looked up first.
pub fn drawing_dir(doc: &document::Document) -> Option<&std::path::Path> {
    doc.source_path
        .as_deref()
        .map(std::path::Path::new)
        .and_then(std::path::Path::parent)
}

/// A colour as the control API writes it: an index number, or
/// `{"rgb": [r, g, b]}`. The error says what was wrong.
pub fn color_from_json(value: &serde_json::Value) -> Result<document::types::Color, &'static str> {
    if let Some(index) = value.as_i64().and_then(|v| i16::try_from(v).ok()) {
        return Ok(document::types::Color::from_index(index));
    }
    if let Some(rgb) = value
        .get("rgb")
        .and_then(serde_json::Value::as_array)
        .filter(|v| v.len() == 3)
    {
        let component = |i: usize| rgb[i].as_u64().and_then(|v| u8::try_from(v).ok());
        return match (component(0), component(1), component(2)) {
            (Some(r), Some(g), Some(b)) => Ok(document::types::Color::from_rgb(r, g, b)),
            _ => Err("RGB components must be 0 through 255"),
        };
    }
    Err("Use an index number or {rgb:[r,g,b]}")
}

/// The control API's form of `color` (see [`color_from_json`]).
pub fn color_to_json(color: document::types::Color) -> serde_json::Value {
    if let Some((r, g, b)) = color.true_color_rgb() {
        serde_json::json!({"rgb": [r, g, b]})
    } else {
        serde_json::json!(color.index())
    }
}

/// Set the properties named by `mask` to ByLayer, as SETBYLAYER does:
/// 1 colour, 2 linetype, 4 lineweight, 8 material, 16 plot style,
/// 128 transparency. A ByBlock property changes only with `change_byblock`.
/// True when anything changed.
pub fn set_by_layer(
    common: &mut document::entities::EntityCommon,
    mask: u8,
    change_byblock: bool,
) -> bool {
    let before = common.clone();
    if mask & 1 != 0 && (change_byblock || common.color != document::types::Color::ByBlock) {
        common.color = document::types::Color::ByLayer;
        common.color_name = None;
        common.color_book_handle = None;
    }
    if mask & 2 != 0 && (change_byblock || !common.linetype.eq_ignore_ascii_case("ByBlock")) {
        common.linetype = "ByLayer".to_string();
        common.linetype_handle = None;
    }
    if mask & 4 != 0
        && (change_byblock || common.line_weight != document::types::LineWeight::ByBlock)
    {
        common.line_weight = document::types::LineWeight::ByLayer;
    }
    if mask & 8 != 0 && (change_byblock || common.material_flags != 1) {
        common.material_flags = 0;
        common.material_handle = None;
    }
    if mask & 16 != 0 && (change_byblock || common.plotstyle_flags != 1) {
        common.plotstyle_flags = 0;
        common.plotstyle_handle = None;
    }
    if mask & 128 != 0
        && (change_byblock || common.transparency != document::types::Transparency::BY_BLOCK)
    {
        common.transparency = document::types::Transparency::BY_LAYER;
    }
    *common != before
}
