//! The units a drawing shows its numbers in, held per thread for the code that
//! formats or sizes something without the document at hand.

use std::cell::Cell;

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

/// Set the per-thread unit context. Properties helpers consult it when
/// they format f64 values into display strings.
pub fn set_unit_context(ctx: UnitContext) {
    UNIT_CTX.with(|c| c.set(ctx));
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
