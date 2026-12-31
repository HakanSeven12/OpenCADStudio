//! Number entry: how a typed length or angle is read.
//!
//! [`parse_entry`] reads one typed value: unit names, mixed units, arithmetic
//! and the feet-inch and degree notations. It consults the user conventions
//! and the host lookups below. The conventions and the host are process-wide
//! statics, not thread-locals: they are user settings, the same for every
//! drawing and every thread. Tests read a per-thread value instead (the unit
//! tests of this crate, and with the `test-hooks` feature the app's tests),
//! so tests that run in parallel cannot race on them.

use std::borrow::Cow;
use std::cell::RefCell;
use std::ops::Range;
use std::sync::{Arc, RwLock};

use ocs_expr::math::is_math_function;
use ocs_expr::{
    eval_dimensioned, eval_math, parse_expr, AngleMode, Dim, DimEnv, DimError, DimErrorKind,
    Dimensioned, Expr, ExprKind, LexErrorKind, ParseError, ParseErrorKind, ParseOptions, Unit,
    UnitTable,
};

use super::common::{self, UnitContext};
use super::coord_parse::CoordKind;
use super::units::insunits_to_mm;

/// How a bare number in a drawing with no insertion unit is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitlessReading {
    FollowMeasurement,
    Inches,
    Millimetres,
    Refuse,
}

/// What the inch mark (`"`) means when the drawing unit is not the inch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InchMarks {
    Convert,
    OneUnitIsOneInch,
}

/// The angle unit that `sin`, `cos` and the like take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrigUnit {
    DrawingAngleUnit,
    Radians,
}

/// User choices for number entry. Saved with the user settings; a choice
/// missing from the saved file takes its default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct EntryConventions {
    pub unitless: UnitlessReading,
    pub inch_marks: InchMarks,
    pub dash_joins_fraction: bool,
    pub decimal_comma: bool,
    pub arithmetic_needs_equals: bool,
    pub check_units: bool,
    pub trig_unit: TrigUnit,
    /// At a point, distance or angle prompt of the command line and dynamic
    /// input, a typed space is part of the entry (`2 m`, `9 1/2"`) instead of
    /// its end.
    pub space_types_a_space: bool,
}

impl EntryConventions {
    /// The conventions before the user changes any.
    pub const DEFAULT: Self = Self {
        unitless: UnitlessReading::FollowMeasurement,
        inch_marks: InchMarks::Convert,
        dash_joins_fraction: false,
        decimal_comma: true,
        arithmetic_needs_equals: false,
        check_units: true,
        trig_unit: TrigUnit::DrawingAngleUnit,
        space_types_a_space: false,
    };
}

impl Default for EntryConventions {
    fn default() -> Self {
        Self::DEFAULT
    }
}

// Process-wide on purpose: user settings, the same for every drawing and thread.
static CONVENTIONS: RwLock<EntryConventions> = RwLock::new(EntryConventions::DEFAULT);

pub fn set_entry_conventions(c: EntryConventions) {
    // A poisoned lock still holds valid plain data: recover, never panic.
    *CONVENTIONS.write().unwrap_or_else(|e| e.into_inner()) = c;
    // A test reads its own thread's value (below), so it sees what it set,
    // and a test that restores the default settings cannot change another.
    #[cfg(any(test, feature = "test-hooks"))]
    TEST_CONVENTIONS.with(|t| t.set(Some(c)));
}

/// The conventions the reader uses.
pub fn entry_conventions() -> EntryConventions {
    // A test reads its thread's value, never the process-wide one, so a test
    // that changes the conventions cannot change another test.
    #[cfg(any(test, feature = "test-hooks"))]
    {
        TEST_CONVENTIONS
            .with(|c| c.get())
            .unwrap_or(EntryConventions::DEFAULT)
    }
    #[cfg(not(any(test, feature = "test-hooks")))]
    {
        stored_entry_conventions()
    }
}

/// The process-wide conventions, whatever a test override says. Only the
/// reader outside tests and this crate's own tests call it.
#[cfg(any(test, not(feature = "test-hooks")))]
pub(crate) fn stored_entry_conventions() -> EntryConventions {
    *CONVENTIONS.read().unwrap_or_else(|e| e.into_inner())
}

/// Host lookups for `$name`, `ans` and `getvar(...)`; none until the app sets them.
pub trait EntryHost: Send + Sync {
    fn variable(&self, name: &str) -> Option<f64>;
    fn ans(&self) -> Option<f64>;
    fn sysvar(&self, name: &str) -> Option<f64>;
}

// Process-wide for the same reason as the conventions.
static HOST: RwLock<Option<Arc<dyn EntryHost>>> = RwLock::new(None);

pub fn set_entry_host(host: Option<Arc<dyn EntryHost>>) {
    // As for the conventions: a test reads its own thread's host (below), so
    // the apps that tests run side by side cannot read each other's.
    #[cfg(any(test, feature = "test-hooks"))]
    TEST_HOST.with(|t| *t.borrow_mut() = host.clone());
    // Poisoned lock: recover, the stored value is still a valid Option.
    *HOST.write().unwrap_or_else(|e| e.into_inner()) = host;
}

/// The host the app set, if any.
pub(crate) fn entry_host() -> Option<Arc<dyn EntryHost>> {
    // As for the conventions: a test reads only its thread's host.
    #[cfg(any(test, feature = "test-hooks"))]
    {
        TEST_HOST.with(|h| h.borrow().clone())
    }
    #[cfg(not(any(test, feature = "test-hooks")))]
    {
        stored_entry_host()
    }
}

/// The process-wide host, whatever a test override says.
#[cfg(any(test, not(feature = "test-hooks")))]
pub(crate) fn stored_entry_host() -> Option<Arc<dyn EntryHost>> {
    HOST.read().unwrap_or_else(|e| e.into_inner()).clone()
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static TEST_CONVENTIONS: std::cell::Cell<Option<EntryConventions>> =
        const { std::cell::Cell::new(None) };
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static TEST_HOST: RefCell<Option<Arc<dyn EntryHost>>> = const { RefCell::new(None) };
}

/// Runs `f` with these conventions on this thread only; puts the previous
/// override back after, also when `f` panics.
#[cfg(test)]
pub(crate) fn with_test_conventions<T>(c: EntryConventions, f: impl FnOnce() -> T) -> T {
    struct Reset(Option<EntryConventions>);
    impl Drop for Reset {
        fn drop(&mut self) {
            TEST_CONVENTIONS.with(|t| t.set(self.0));
        }
    }
    let _reset = Reset(TEST_CONVENTIONS.with(|t| t.replace(Some(c))));
    f()
}

/// Runs `f` with this host on this thread only; puts the previous override
/// back after, also when `f` panics.
#[cfg(test)]
pub(crate) fn with_test_host<T>(host: Option<Arc<dyn EntryHost>>, f: impl FnOnce() -> T) -> T {
    struct Reset(Option<Arc<dyn EntryHost>>);
    impl Drop for Reset {
        fn drop(&mut self) {
            TEST_HOST.with(|t| *t.borrow_mut() = self.0.take());
        }
    }
    let _reset = Reset(TEST_HOST.with(|t| t.replace(host)));
    f()
}

// ── The reader ─────────────────────────────────────────────────────────────

/// What a plain number in a Length entry counts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LengthBase {
    /// The drawing's unit (INSUNITS). Most entries.
    Drawing,
    /// A fixed unit, in millimetres per unit: paper sizes and margins in the
    /// paper's unit (25.4 or 1.0), lineweights (1.0).
    Fixed(f64),
}

/// What one typed value is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EntryKind {
    /// A distance, size or offset.
    Length(LengthBase),
    /// An angular size.
    Angle,
    /// An angle measured from ANGBASE in the ANGDIR sense.
    Direction,
    /// A scale, factor, ratio or percentage.
    Scalar,
    /// A whole number.
    Count,
}

/// A length in the drawing's unit: the kind most entries read.
pub const LENGTH: EntryKind = EntryKind::Length(LengthBase::Drawing);

impl EntryKind {
    /// The translated noun. Each one is a literal here so the catalog check
    /// sees it.
    fn noun(self) -> Cow<'static, str> {
        match self {
            EntryKind::Length(_) => crate::t!("a length"),
            EntryKind::Angle => crate::t!("an angle"),
            EntryKind::Direction => crate::t!("a direction"),
            EntryKind::Scalar => crate::t!("a number"),
            EntryKind::Count => crate::t!("a whole number"),
        }
    }
}

/// What a value of the wrong kind turned out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    Number,
    Length,
    Area,
    Volume,
    /// A length to another power (`2m^4`, `1/2m`).
    LengthPower,
    Angle,
}

impl Found {
    fn of(dim: Dim) -> Self {
        match dim {
            Dim::Plain => Found::Number,
            Dim::Length(1) => Found::Length,
            Dim::Length(2) => Found::Area,
            Dim::Length(3) => Found::Volume,
            Dim::Length(_) => Found::LengthPower,
            Dim::Angle => Found::Angle,
        }
    }
}

impl std::fmt::Display for Found {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Found::Number => crate::t!("a number"),
            Found::Length => crate::t!("a length"),
            Found::Area => crate::t!("an area"),
            Found::Volume => crate::t!("a volume"),
            Found::LengthPower => crate::t!("a value with length units"),
            Found::Angle => crate::t!("an angle"),
        };
        f.write_str(&text)
    }
}

/// Why a typed value cannot be read.
#[derive(Debug, Clone, PartialEq)]
pub enum EntryError {
    /// Nothing typed.
    Empty,
    /// Text that is not a value: the byte range in the typed text, and what
    /// is wrong there.
    Syntax(Range<usize>, Unreadable),
    UnknownUnit(String),
    /// A value of the wrong kind.
    WrongKind {
        expected: EntryKind,
        found: Found,
    },
    DivisionByZero,
    NotWhole,
    /// Infinite, or larger than `MAX_TYPED_MAGNITUDE`.
    OutOfRange,
    /// Not a real number (`sqrt(-1)`, `(-8)^(1/3)`).
    NotReal,
    /// A unit name in a unitless drawing, with `UnitlessReading::Refuse`.
    UnitlessDrawing,
    /// Arithmetic without a leading `=`, with `arithmetic_needs_equals`.
    NeedsEquals,
    /// A top-level comma, with `decimal_comma` off.
    CommaNotDecimal,
    /// Arithmetic that mixes dimensions (`2m*3m + 1m`, `2m + 30deg`).
    UnitMismatch,
}

/// What is wrong in text that is not a value.
#[derive(Debug, Clone, PartialEq)]
pub enum Unreadable {
    /// Nothing more exact to say.
    Other,
    UnexpectedChar(char),
    /// A token in a place where it cannot go, as typed.
    UnexpectedToken(String),
    InvalidNumber(String),
    MissingParen,
    UnexpectedEnd,
    /// A `$` with no name after it.
    MissingVarName,
    TooLong,
    TooDeep,
    UnknownFunction(String),
    /// A bare name that is no constant (`x + 1`).
    UnknownName(String),
    /// A `$name` the host does not know.
    UnknownVariable(String),
    /// A `getvar(name)` the host does not know.
    UnknownSysvar(String),
    /// `ans` before any result.
    NoPreviousResult,
}

impl EntryError {
    /// This error with its text range moved `by` bytes on, for text read as
    /// one part of a longer entry.
    fn shifted(self, by: usize) -> Self {
        match self {
            EntryError::Syntax(r, why) => EntryError::Syntax(r.start + by..r.end + by, why),
            other => other,
        }
    }
}

impl std::fmt::Display for EntryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            EntryError::Empty => crate::t!("enter a value"),
            EntryError::Syntax(_, why) => why.message(),
            EntryError::UnknownUnit(unit) => crate::tf!("unknown unit '{}'", unit),
            EntryError::WrongKind { expected, found } => {
                crate::tf!("expected {}, found {}", expected.noun(), found)
            }
            EntryError::DivisionByZero => crate::t!("division by zero"),
            EntryError::NotWhole => crate::t!("expected a whole number"),
            EntryError::OutOfRange => crate::t!("value is out of range"),
            EntryError::NotReal => crate::t!("result is not a real number"),
            EntryError::UnitlessDrawing => {
                crate::t!("this drawing has no unit; unit names are off")
            }
            EntryError::NeedsEquals => crate::t!("start arithmetic with ="),
            EntryError::CommaNotDecimal => crate::t!("a comma cannot be a decimal point here"),
            EntryError::UnitMismatch => crate::t!("units do not match"),
        };
        f.write_str(&text)
    }
}

impl std::error::Error for EntryError {}

impl Unreadable {
    // The calculator's messages: the same problem reads the same everywhere.
    fn message(&self) -> Cow<'static, str> {
        match self {
            Unreadable::Other => crate::t!("cannot read this value"),
            Unreadable::UnexpectedChar(c) => crate::tf!("unexpected character '{}'", c),
            Unreadable::UnexpectedToken(token) => crate::tf!("unexpected '{}'", token),
            Unreadable::InvalidNumber(text) => crate::tf!("invalid number '{}'", text),
            Unreadable::MissingParen => crate::t!("missing ')'"),
            Unreadable::UnexpectedEnd => crate::t!("unexpected end of expression"),
            Unreadable::MissingVarName => crate::t!("Type a variable name after $"),
            Unreadable::TooLong => crate::t!("expression is too long"),
            Unreadable::TooDeep => crate::t!("expression is too deeply nested"),
            Unreadable::UnknownFunction(name) => crate::tf!("unknown function '{}'", name),
            Unreadable::UnknownName(name) => crate::tf!("Unknown name {}", name),
            Unreadable::UnknownVariable(name) => crate::tf!("Unknown variable ${}", name),
            Unreadable::UnknownSysvar(name) => crate::tf!("Unknown system variable {}", name),
            Unreadable::NoPreviousResult => crate::t!("no previous result yet"),
        }
    }
}

impl From<DimError> for EntryError {
    fn from(e: DimError) -> Self {
        match e.kind {
            DimErrorKind::DivisionByZero => EntryError::DivisionByZero,
            DimErrorKind::Mismatch(_)
            | DimErrorKind::LengthPowerNotWhole
            | DimErrorKind::PowerTooLarge => EntryError::UnitMismatch,
            // A point or a cell range in the text.
            DimErrorKind::Unsupported => EntryError::Syntax(e.span, Unreadable::Other),
        }
    }
}

thread_local! {
    static LAST_ERROR: RefCell<Option<EntryError>> = const { RefCell::new(None) };
}

/// The error of the last failed read on this thread, cleared by a good read.
/// A wrapper that returns `Option` loses the reason; its caller reads it here.
pub fn last_entry_error() -> Option<EntryError> {
    LAST_ERROR.with(|e| e.borrow().clone())
}

/// The unit names a box of each kind takes, for [`ends_in_unit_start`].
/// A test checks each against the engine's table.
pub(crate) const LENGTH_UNIT_NAMES: [&str; 9] =
    ["mm", "cm", "dm", "m", "km", "in", "ft", "yd", "mi"];
pub(crate) const ANGLE_UNIT_NAMES: [&str; 6] = ["deg", "d", "rad", "r", "grad", "g"];

/// Whether `text`, typed so far into a box that reads `kind`, ends in a
/// number and then a unit name or the start of one (`2c` on the way to
/// `2cm`, `45d`). A letter that makes such text continues the number; other
/// letters start a keyword.
pub fn ends_in_unit_start(text: &str, kind: EntryKind) -> bool {
    let names: &[&str] = match kind {
        EntryKind::Length(_) => &LENGTH_UNIT_NAMES,
        EntryKind::Angle | EntryKind::Direction => &ANGLE_UNIT_NAMES,
        EntryKind::Scalar | EntryKind::Count => &[],
    };
    let before = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let run = text[before.len()..].to_ascii_lowercase();
    !run.is_empty()
        && before
            .trim_end()
            .ends_with(|c: char| c.is_ascii_digit() || c == '.')
        && names.iter().any(|name| name.starts_with(&run))
}

/// [`last_entry_error`], and clear it, so the next look sees only a newer read.
pub fn take_last_entry_error() -> Option<EntryError> {
    LAST_ERROR.with(|e| e.borrow_mut().take())
}

/// One typed value of `kind`. Lengths in the base's unit, angles and
/// directions in radians.
pub fn parse_entry(text: &str, kind: EntryKind) -> Result<f64, EntryError> {
    remember(read_entry(text, kind, true))
}

impl crate::catalog::paper_catalog::PaperUnits {
    /// How a typed paper distance reads: a plain number is in this unit, not
    /// the drawing's, and a unit name converts (`1in` in a millimetre sheet).
    pub fn entry_kind(self) -> EntryKind {
        EntryKind::Length(LengthBase::Fixed(self.to_mm(1.0)))
    }

    /// A typed paper distance in this unit, or `None` when the text does not
    /// read as one.
    pub fn read(self, text: &str) -> Option<f64> {
        parse_entry(text, self.entry_kind())
            .ok()
            .filter(|value| value.is_finite())
    }
}

/// [`parse_entry`], but a comma at the top level is refused whatever the
/// conventions say. `parse_length`, `parse_angle` and `parse_direction`
/// never took a comma: some callers try them on text that may still be a
/// coordinate (`300,50`), where the comma separates the parts.
pub(crate) fn parse_entry_without_comma(text: &str, kind: EntryKind) -> Result<f64, EntryError> {
    remember(read_entry(text, kind, false))
}

fn remember<T: Clone>(result: Result<T, EntryError>) -> Result<T, EntryError> {
    LAST_ERROR.with(|e| *e.borrow_mut() = result.as_ref().err().cloned());
    result
}

fn read_entry(text: &str, kind: EntryKind, comma_allowed: bool) -> Result<f64, EntryError> {
    let body = text.trim_start();
    let mut offset = text.len() - body.len();
    let (has_equals, body) = match body.strip_prefix('=') {
        Some(rest) => {
            offset += 1;
            let rest_trimmed = rest.trim_start();
            offset += rest.len() - rest_trimmed.len();
            (true, rest_trimmed)
        }
        None => (false, body),
    };
    let body = body.trim_end();
    // Error ranges come back relative to `body`; shift them to `text`.
    read_body(body, has_equals, kind, comma_allowed).map_err(|e| e.shifted(offset))
}

fn read_body(
    body: &str,
    has_equals: bool,
    kind: EntryKind,
    comma_allowed: bool,
) -> Result<f64, EntryError> {
    if body.is_empty() {
        return Err(EntryError::Empty);
    }
    let conv = entry_conventions();
    let body = top_level_commas(body, conv.decimal_comma && comma_allowed)?;
    let angular = matches!(kind, EntryKind::Angle | EntryKind::Direction);
    // A bearing is the whole entry and takes no arithmetic. Text that only
    // starts with a compass letter but is no bearing (`sin(30)`, `sqrt(2)`)
    // goes on to the arithmetic reader, so every function works here too.
    if angular && body.starts_with(['N', 'S', 'E', 'W', 'n', 's', 'e', 'w']) {
        if let Some(radians) = common::parse_bearing(&body) {
            return in_range(finish_angle(radians, kind));
        }
    }
    let table = if angular {
        UnitTable::Angle
    } else {
        UnitTable::Length
    };
    let mut expr = parse_expr(&body, ParseOptions::entry(table, dash_joins_fraction(conv)))
        .map_err(parse_error)?;
    if conv.arithmetic_needs_equals && !has_equals && !is_one_number(&expr) {
        return Err(EntryError::NeedsEquals);
    }
    let mut env = EntryEnv::new(kind, common::unit_context(), conv);
    if env.refuses_names
        && any_node(&expr, &|k| {
            matches!(k, ExprKind::Quantity(_, Unit::Length(_)))
        })
    {
        return Err(EntryError::UnitlessDrawing);
    }
    resolve_getvar(&mut expr)?;
    let value = eval_dimensioned(&expr, &mut env, conv.check_units)?;
    in_range(convert(value, kind, env.angle_rad)?)
}

fn in_range(value: f64) -> Result<f64, EntryError> {
    // A NaN is no number at all, not a number too large.
    if value.is_nan() {
        Err(EntryError::NotReal)
    } else if common::typed_value_in_range(value) {
        Ok(value)
    } else {
        Err(EntryError::OutOfRange)
    }
}

/// A comma at paren depth 0 is a decimal point when the user allows it;
/// inside parentheses it separates function arguments. `.` has the same
/// byte length, so error ranges stay valid.
fn top_level_commas(body: &str, decimal_comma: bool) -> Result<Cow<'_, str>, EntryError> {
    if !body.contains(',') {
        return Ok(Cow::Borrowed(body));
    }
    let mut depth = 0i32;
    let mut out = String::with_capacity(body.len());
    for c in body.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth <= 0 => {
                if !decimal_comma {
                    return Err(EntryError::CommaNotDecimal);
                }
                out.push('.');
                continue;
            }
            _ => {}
        }
        out.push(c);
    }
    Ok(Cow::Owned(out))
}

fn parse_error(e: ParseError) -> EntryError {
    let why = match e.kind {
        ParseErrorKind::UnknownUnit(unit) => return EntryError::UnknownUnit(unit),
        ParseErrorKind::Empty => return EntryError::Empty,
        ParseErrorKind::Lex(LexErrorKind::UnexpectedChar(c)) => Unreadable::UnexpectedChar(c),
        ParseErrorKind::Lex(LexErrorKind::InvalidNumber(text)) => Unreadable::InvalidNumber(text),
        ParseErrorKind::Lex(LexErrorKind::MissingVarName) => Unreadable::MissingVarName,
        ParseErrorKind::UnexpectedToken(token) => Unreadable::UnexpectedToken(token.describe()),
        ParseErrorKind::UnexpectedEnd => Unreadable::UnexpectedEnd,
        ParseErrorKind::MissingCloseParen => Unreadable::MissingParen,
        ParseErrorKind::InputTooLong => Unreadable::TooLong,
        ParseErrorKind::TooDeeplyNested => Unreadable::TooDeep,
        // Forms an entry does not turn on: quoted names, brackets, points,
        // assignments and cell ranges.
        ParseErrorKind::Lex(LexErrorKind::InvalidQuotedIdent)
        | ParseErrorKind::MissingCloseBracket
        | ParseErrorKind::InvalidPointArity
        | ParseErrorKind::AssignRequiresDollar(_)
        | ParseErrorKind::ExpectedRangeEnd => Unreadable::Other,
    };
    EntryError::Syntax(e.span, why)
}

/// One number, perhaps with a unit and a sign: what an entry may hold
/// without `=` when the user asks for it. The parser makes each notation
/// (`9 1/2"`, `5'-9"`, `45d30'`) one node.
fn is_one_number(expr: &Expr) -> bool {
    let single = |k: &ExprKind| matches!(k, ExprKind::Number(_) | ExprKind::Quantity(..));
    match &expr.kind {
        ExprKind::Neg(inner) => single(&inner.kind),
        k => single(k),
    }
}

fn any_node(expr: &Expr, pred: &impl Fn(&ExprKind) -> bool) -> bool {
    let mut found = false;
    each_node(expr, &mut |node| found |= pred(&node.kind));
    found
}

/// Calls `visit` on `expr` and every node below it, left to right.
fn each_node<'a>(expr: &'a Expr, visit: &mut impl FnMut(&'a Expr)) {
    visit(expr);
    match &expr.kind {
        ExprKind::Add(a, b)
        | ExprKind::Sub(a, b)
        | ExprKind::Mul(a, b)
        | ExprKind::Div(a, b)
        | ExprKind::Rem(a, b)
        | ExprKind::Mod(a, b)
        | ExprKind::Pow(a, b) => {
            each_node(a, visit);
            each_node(b, visit);
        }
        ExprKind::Neg(a) => each_node(a, visit),
        ExprKind::Call(_, args) | ExprKind::Point(args) => {
            args.iter().for_each(|c| each_node(c, visit));
        }
        // Leaves, each named, so a new kind with children does not compile
        // until the walk handles it.
        ExprKind::Number(_)
        | ExprKind::Quantity(..)
        | ExprKind::Ident(_)
        | ExprKind::QuotedIdent(_)
        | ExprKind::Var(_)
        | ExprKind::Ans
        | ExprKind::Range(..) => {}
    }
}

/// `getvar(name)` takes a bare name, which the evaluator would read as an
/// unknown identifier, so each one becomes its value before evaluation.
fn resolve_getvar(expr: &mut Expr) -> Result<(), EntryError> {
    match &mut expr.kind {
        ExprKind::Call(name, args) if name.eq_ignore_ascii_case("getvar") => {
            let value = match args.as_slice() {
                [Expr {
                    kind: ExprKind::Ident(var),
                    ..
                }] => entry_host()
                    .and_then(|h| h.sysvar(var))
                    .ok_or_else(|| Unreadable::UnknownSysvar(var.clone())),
                _ => Err(Unreadable::Other),
            };
            let value = value.map_err(|why| EntryError::Syntax(expr.span.clone(), why))?;
            expr.kind = ExprKind::Number(value);
            Ok(())
        }
        ExprKind::Add(a, b)
        | ExprKind::Sub(a, b)
        | ExprKind::Mul(a, b)
        | ExprKind::Div(a, b)
        | ExprKind::Rem(a, b)
        | ExprKind::Mod(a, b)
        | ExprKind::Pow(a, b) => {
            resolve_getvar(a)?;
            resolve_getvar(b)
        }
        ExprKind::Neg(a) => resolve_getvar(a),
        ExprKind::Call(_, args) | ExprKind::Point(args) => {
            args.iter_mut().try_for_each(resolve_getvar)
        }
        // Leaves, named for the same reason as in `any_node`.
        ExprKind::Number(_)
        | ExprKind::Quantity(..)
        | ExprKind::Ident(_)
        | ExprKind::QuotedIdent(_)
        | ExprKind::Var(_)
        | ExprKind::Ans
        | ExprKind::Range(..) => Ok(()),
    }
}

/// The value of an evaluated entry as `kind`.
fn convert(d: Dimensioned, kind: EntryKind, angle_rad: f64) -> Result<f64, EntryError> {
    let wrong = || EntryError::WrongKind {
        expected: kind,
        found: Found::of(d.dim),
    };
    match kind {
        // A length is already in the base's unit: the evaluator converts
        // each unit name at its literal.
        EntryKind::Length(_) => match d.dim {
            Dim::Plain | Dim::Length(1) => Ok(d.value),
            _ => Err(wrong()),
        },
        EntryKind::Angle | EntryKind::Direction => {
            let radians = match d.dim {
                Dim::Angle => d.value,
                Dim::Plain => d.value * angle_rad,
                _ => return Err(wrong()),
            };
            Ok(finish_angle(radians, kind))
        }
        EntryKind::Scalar => match d.dim {
            Dim::Plain => Ok(d.value),
            _ => Err(wrong()),
        },
        EntryKind::Count => match d.dim {
            Dim::Plain if (d.value - d.value.round()).abs() <= 1e-9 => Ok(d.value.round()),
            Dim::Plain => Err(EntryError::NotWhole),
            _ => Err(wrong()),
        },
    }
}

/// A Direction measures from ANGBASE in the ANGDIR sense; an Angle is a size.
fn finish_angle(radians: f64, kind: EntryKind) -> f64 {
    match kind {
        EntryKind::Direction => common::direction_from_typed(radians),
        _ => radians,
    }
}

/// The evaluator's view of the drawing, the conventions and the host.
struct EntryEnv {
    plain_mm: f64,
    inch_mm: f64,
    angle_rad: f64,
    trig: TrigUnit,
    /// A unitless drawing whose user refuses unit names there.
    refuses_names: bool,
}

impl EntryEnv {
    fn new(kind: EntryKind, ctx: UnitContext, conv: EntryConventions) -> Self {
        let mut refuses_names = false;
        let (plain_mm, inch_mm) = match kind {
            // Paper and lineweight units are not the drawing's, so the
            // feet-inch display does not apply to them: a mark is an inch.
            EntryKind::Length(LengthBase::Fixed(mm)) => (mm, 25.4),
            _ => {
                let plain_mm = match insunits_to_mm(ctx.insunits) {
                    Some(mm) if ctx.insunits != 0 => mm,
                    // INSUNITS 0, or a code with no size: no unit is right.
                    _ => match conv.unitless {
                        UnitlessReading::FollowMeasurement if ctx.measurement == 0 => 25.4,
                        UnitlessReading::FollowMeasurement => 1.0,
                        UnitlessReading::Inches => 25.4,
                        UnitlessReading::Millimetres => 1.0,
                        UnitlessReading::Refuse => {
                            refuses_names = true;
                            1.0
                        }
                    },
                };
                // Feet and inch marks convert to the drawing's unit, except in
                // a feet-inch display (1 unit = 1 inch), with the old-reading
                // preference, and in a drawing that refuses unit names.
                let marks_follow = matches!(ctx.lunits, 3 | 4)
                    || conv.inch_marks == InchMarks::OneUnitIsOneInch
                    || refuses_names;
                (plain_mm, if marks_follow { plain_mm } else { 25.4 })
            }
        };
        let angle_rad = match ctx.aunits {
            2 => std::f64::consts::PI / 200.0,
            3 => 1.0,
            _ => std::f64::consts::PI / 180.0,
        };
        Self {
            plain_mm,
            inch_mm,
            angle_rad,
            trig: conv.trig_unit,
            refuses_names,
        }
    }
}

fn plain(value: f64) -> Dimensioned {
    Dimensioned {
        value,
        dim: Dim::Plain,
    }
}

fn angle(value: f64) -> Dimensioned {
    Dimensioned {
        value,
        dim: Dim::Angle,
    }
}

impl DimEnv for EntryEnv {
    type Error = EntryError;

    fn plain_length_mm(&self) -> f64 {
        self.plain_mm
    }

    fn inch_mark_mm(&self) -> f64 {
        self.inch_mm
    }

    fn plain_angle_rad(&self) -> f64 {
        self.angle_rad
    }

    fn resolve_ident(&mut self, name: &str, span: Range<usize>) -> Result<Dimensioned, EntryError> {
        // `pi` only: a lone `e` or `E` is a command keyword (East, Exit,
        // Endpoint), never Euler's number.
        if name.eq_ignore_ascii_case("pi") {
            Ok(plain(std::f64::consts::PI))
        } else {
            Err(EntryError::Syntax(
                span,
                Unreadable::UnknownName(name.to_string()),
            ))
        }
    }

    fn resolve_var(&mut self, name: &str, span: Range<usize>) -> Result<Dimensioned, EntryError> {
        entry_host()
            .and_then(|h| h.variable(name))
            .map(plain)
            .ok_or_else(|| EntryError::Syntax(span, Unreadable::UnknownVariable(name.to_string())))
    }

    fn resolve_ans(&mut self, span: Range<usize>) -> Result<Dimensioned, EntryError> {
        entry_host()
            .and_then(|h| h.ans())
            .map(plain)
            .ok_or(EntryError::Syntax(span, Unreadable::NoPreviousResult))
    }

    fn call(
        &mut self,
        name: &str,
        args: &[Dimensioned],
        span: Range<usize>,
    ) -> Result<Dimensioned, EntryError> {
        let bad = || EntryError::Syntax(span.clone(), Unreadable::Other);
        // A plain number, or a length (already in plain length units).
        let number = |d: &Dimensioned| match d.dim {
            Dim::Plain | Dim::Length(1) => Ok(d.value),
            _ => Err(bad()),
        };
        let only_plain = |d: &Dimensioned| match d.dim {
            Dim::Plain => Ok(d.value),
            _ => Err(bad()),
        };
        let lower = name.to_ascii_lowercase();
        let math = |vals: &[f64]| eval_math(&lower, vals, AngleMode::Radians);
        match lower.as_str() {
            "sin" | "cos" | "tan" | "sec" | "csc" | "cot" => {
                let [a] = args else { return Err(bad()) };
                let radians = match (a.dim, self.trig) {
                    (Dim::Angle, _) => a.value,
                    (Dim::Plain, TrigUnit::DrawingAngleUnit) => a.value * self.angle_rad,
                    (Dim::Plain, TrigUnit::Radians) => a.value,
                    _ => return Err(bad()),
                };
                Ok(plain(math(&[radians]).map_err(|_| bad())?))
            }
            "asin" | "acos" | "atan" | "atan2" | "asec" | "acsc" | "acot" => {
                let vals = args.iter().map(only_plain).collect::<Result<Vec<_>, _>>()?;
                Ok(angle(math(&vals).map_err(|_| bad())?))
            }
            // Not as dynamic input reads it: there atand(x) is x in degrees
            // (`x.to_degrees()`). Here atand(x) is atan(x) and atand(a, b) is
            // atan(b / a), each an angle, so the drawing's angle unit applies.
            "atand" => match args {
                [x] => Ok(angle(only_plain(x)?.atan())),
                [a, b] => Ok(angle((only_plain(b)? / only_plain(a)?).atan())),
                _ => Err(bad()),
            },
            "ptdist" | "ptangle" => {
                let [x1, y1, x2, y2] = args else {
                    return Err(bad());
                };
                let dx = number(x2)? - number(x1)?;
                let dy = number(y2)? - number(y1)?;
                Ok(if lower == "ptdist" {
                    plain(dx.hypot(dy))
                } else {
                    angle(dy.atan2(dx))
                })
            }
            _ if !is_math_function(&lower) => Err(EntryError::Syntax(
                span.clone(),
                Unreadable::UnknownFunction(name.to_string()),
            )),
            _ => {
                let vals = args.iter().map(number).collect::<Result<Vec<_>, _>>()?;
                Ok(plain(math(&vals).map_err(|_| bad())?))
            }
        }
    }
}

// ── Formulas ───────────────────────────────────────────────────────────────

/// `source`, a typed formula that may hold names, with each number in an
/// entry's notation written as a plain number: a length in the drawing's unit,
/// an angle in degrees (`2m + gap` in a millimetre drawing is `2000 + gap`).
/// The notation is the one [`parse_entry`] reads, with the same conventions.
///
/// The formula is stored in the drawing, where another program must be able
/// to read it, and where a later change of INSUNITS must not change what it
/// is worth. So a unit is used once, when the formula is typed.
///
/// `expected` is what the formula gives, when the caller knows: units of the
/// other kind are refused, `30'` is minutes in an angle, and a plain number in
/// an angle counts the drawing's angle unit. With `None` the units decide,
/// lengths first, and a plain number is only a number.
///
/// Text that is no formula comes back as typed: its reader says what is wrong.
pub fn formula_in_drawing_units(
    source: &str,
    expected: Option<UnitTable>,
) -> Result<String, EntryError> {
    let body = source.trim();
    let body = body.strip_prefix('=').unwrap_or(body).trim_start();
    match expected {
        Some(table) => formula_as(body, table, true),
        None => formula_as(body, UnitTable::Length, false)
            .or_else(|first| formula_as(body, UnitTable::Angle, false).map_err(|_| first)),
    }
    .or_else(|error| match error {
        EntryError::Syntax(..) | EntryError::Empty => Ok(body.to_string()),
        error => Err(error),
    })
}

/// [`formula_in_drawing_units`] with the units of `table`; `known` when the
/// formula must give that kind.
fn formula_as(body: &str, table: UnitTable, known: bool) -> Result<String, EntryError> {
    let conv = entry_conventions();
    let body = top_level_commas(body, conv.decimal_comma)?;
    let mut options = ParseOptions::entry(table, dash_joins_fraction(conv));
    options.lex.backtick_idents = true;
    let expr = parse_expr(&body, options).map_err(parse_error)?;

    let has_unit = |unit: fn(&Unit) -> bool| {
        any_node(&expr, &|k| matches!(k, ExprKind::Quantity(_, u) if unit(u)))
    };
    let lengths = has_unit(|u| matches!(u, Unit::Length(_) | Unit::InchMark(_)));
    let angles = has_unit(|u| matches!(u, Unit::Angle(_)));
    // No function of a formula takes an angle, so a length and an angle
    // together are always a mistake. The names carry no unit to check.
    if lengths && angles {
        return Err(EntryError::UnitMismatch);
    }
    if known && angles && table == UnitTable::Length {
        return Err(EntryError::WrongKind {
            expected: LENGTH,
            found: Found::Angle,
        });
    }
    let kind = match table {
        UnitTable::Length => LENGTH,
        UnitTable::Angle => EntryKind::Angle,
    };
    let mut env = EntryEnv::new(kind, common::unit_context(), conv);
    if env.refuses_names && has_unit(|u| matches!(u, Unit::Length(_))) {
        return Err(EntryError::UnitlessDrawing);
    }
    // With no names the whole formula has a kind to check (`2m * 3m` is an
    // area). A function that only the formula's own reader knows is its call.
    if known && !has_names(&expr) {
        let whole = eval_dimensioned(&expr, &mut env, conv.check_units)
            .and_then(|value| convert(value, kind, env.angle_rad));
        if let Err(error) = whole {
            if !matches!(error, EntryError::Syntax(..)) {
                return Err(error);
            }
        }
    }

    // What to write over, left to right: each constant that is an angle as a
    // whole, then each number in a notation the formula's reader cannot read.
    let mut constants = Vec::new();
    if known && table == UnitTable::Angle {
        angle_constants(&expr, &mut constants);
    }
    let mut numbers: Vec<&Expr> = constants.clone();
    each_node(&expr, &mut |node| {
        let inside =
            |outer: &&Expr| outer.span.start <= node.span.start && node.span.end <= outer.span.end;
        let notation = match node.kind {
            ExprKind::Quantity(..) => true,
            ExprKind::Number(_) => body[node.span.clone()].parse::<f64>().is_err(),
            _ => false,
        };
        if notation && !constants.iter().any(inside) {
            numbers.push(node);
        }
    });
    numbers.sort_by_key(|number| number.span.start);

    let mut out = String::with_capacity(body.len());
    let mut copied = 0;
    for number in numbers {
        let constant = constants.iter().any(|c| std::ptr::eq(*c, number));
        let read = eval_dimensioned(number, &mut env, true)?;
        let value = match read.dim {
            Dim::Angle => read.value.to_degrees(),
            Dim::Plain if constant => (read.value * env.angle_rad).to_degrees(),
            _ => read.value,
        };
        out.push_str(&body[copied..number.span.start]);
        out.push_str(&formula_number(in_range(value)?));
        copied = number.span.end;
    }
    out.push_str(&body[copied..]);
    Ok(out)
}

fn has_names(expr: &Expr) -> bool {
    any_node(expr, &|k| {
        matches!(k, ExprKind::Ident(_) | ExprKind::QuotedIdent(_))
    })
}

/// The parts of an angle formula that are angles themselves and hold plain
/// numbers only, so the drawing's angle unit applies to them: the `50` of
/// `ang1 + 50`, not the `2` of `2 * ang1`. Nothing in a drawing that counts
/// degrees, where the text can stay as typed.
fn angle_constants<'a>(expr: &'a Expr, out: &mut Vec<&'a Expr>) {
    if matches!(common::unit_context().aunits, 2 | 3) {
        collect_angle_constants(expr, out);
    }
}

fn collect_angle_constants<'a>(expr: &'a Expr, out: &mut Vec<&'a Expr>) {
    if !has_names(expr) {
        let computable = !any_node(expr, &|k| {
            matches!(
                k,
                ExprKind::Quantity(..) | ExprKind::Call(..) | ExprKind::Var(_) | ExprKind::Ans
            )
        });
        if computable {
            out.push(expr);
            return;
        }
    }
    match &expr.kind {
        ExprKind::Neg(a) => collect_angle_constants(a, out),
        ExprKind::Add(a, b) | ExprKind::Sub(a, b) => {
            collect_angle_constants(a, out);
            collect_angle_constants(b, out);
        }
        // A number times or over an angle only scales it.
        ExprKind::Call(name, args) if matches!(name.as_str(), "abs" | "min" | "max") => {
            args.iter().for_each(|a| collect_angle_constants(a, out));
        }
        _ => {}
    }
}

/// `value` to 15 significant digits, with no exponent: `3.3ft` is `1005.84`,
/// not the `1005.8399999999999` that the conversion leaves.
fn formula_number(value: f64) -> String {
    let rounded: f64 = format!("{value:.14e}").parse().unwrap_or(value);
    rounded.to_string()
}

// ── Coordinates ────────────────────────────────────────────────────────────

/// One typed point: `x,y`, `x,y,z`, `distance<angle`, `distance<angle,z` or
/// `distance<angle<elevation`. A leading `@` makes it relative to the last
/// point, `#` absolute, `*` or `#*` absolute along the world axes, `@*`
/// relative along the world axes.
///
/// A comma or a semicolon at the top level separates the parts, so no part
/// meets the decimal-comma rule; a comma inside parentheses (`atand(1,2)`)
/// stays with its function. Each X, Y, Z and distance is a Length in the
/// drawing's unit, the angle after `<` a Direction, and the elevation after
/// a second `<` an Angle: a rise out of the plane, not a compass direction.
pub fn parse_coord_entry(text: &str) -> Result<(glam::DVec3, CoordKind), EntryError> {
    remember(read_coord(text))
}

/// Whether a dash joins a whole number to its fraction (`9-1/2` is 9.5): with
/// the user's preference, and always in a drawing that shows fractions
/// (LUNITS 4 architectural, 5 fractional), where that is how a mixed number
/// is typed.
fn dash_joins_fraction(conv: EntryConventions) -> bool {
    conv.dash_joins_fraction || matches!(common::unit_context().lunits, 4 | 5)
}

/// The coordinate prefix at the start of `trimmed`, and its length in bytes.
fn coord_prefix(trimmed: &str) -> (CoordKind, usize) {
    if trimmed.starts_with("@*") {
        (CoordKind::WorldRelative, 2)
    } else if trimmed.starts_with("#*") {
        (CoordKind::World, 2)
    } else if trimmed.starts_with('*') {
        (CoordKind::World, 1)
    } else if trimmed.starts_with('@') {
        (CoordKind::Relative, 1)
    } else if trimmed.starts_with('#') {
        (CoordKind::Absolute, 1)
    } else {
        (CoordKind::Default, 0)
    }
}

/// Whether a readable coordinate says nothing about its height: `x,y` or
/// `distance<angle`.
pub fn coord_leaves_height_open(text: &str) -> bool {
    let trimmed = text.trim();
    let piece = Piece {
        at: 0,
        text: &trimmed[coord_prefix(trimmed).1..],
        before: None,
        after: None,
    };
    match piece.split(&['<'])[..] {
        [cartesian] => cartesian.split(&[',', ';']).len() == 2,
        [_, angles] => angles.split(&[',', ';']).len() == 1,
        _ => false,
    }
}

fn read_coord(text: &str) -> Result<(glam::DVec3, CoordKind), EntryError> {
    let start = text.len() - text.trim_start().len();
    let trimmed = text.trim();
    let (kind, prefix) = coord_prefix(trimmed);
    let rest = Piece {
        at: start + prefix,
        text: &trimmed[prefix..],
        before: None,
        after: None,
    };
    if rest.text.trim().is_empty() {
        return Err(EntryError::Empty);
    }
    let point = match rest.split(&['<'])[..] {
        [cartesian] => match cartesian.split(&[',', ';'])[..] {
            [x, y] => glam::DVec3::new(x.read(LENGTH)?, y.read(LENGTH)?, 0.0),
            [x, y, z] => glam::DVec3::new(x.read(LENGTH)?, y.read(LENGTH)?, z.read(LENGTH)?),
            // One value, or more than three, is no point.
            _ => return Err(EntryError::Syntax(rest.range(), Unreadable::Other)),
        },
        [distance, angles] => {
            let distance = distance.alone()?.read(LENGTH)?;
            let (angle, z) = match angles.split(&[',', ';'])[..] {
                [angle] => (angle.read(EntryKind::Direction)?, 0.0),
                [angle, z] => (angle.read(EntryKind::Direction)?, z.read(LENGTH)?),
                [_, _, extra, ..] => return Err(extra.stray()),
                [] => unreachable!("split always gives one piece"),
            };
            glam::DVec3::new(distance * angle.cos(), distance * angle.sin(), z)
        }
        [distance, azimuth, elevation] => {
            let distance = distance.alone()?.read(LENGTH)?;
            let azimuth = azimuth.alone()?.read(EntryKind::Direction)?;
            let elevation = elevation.alone()?.read(EntryKind::Angle)?;
            let horizontal = distance * elevation.cos();
            glam::DVec3::new(
                horizontal * azimuth.cos(),
                horizontal * azimuth.sin(),
                distance * elevation.sin(),
            )
        }
        [_, _, _, extra, ..] => return Err(extra.stray()),
        [] => unreachable!("split always gives one piece"),
    };
    Ok((point, kind))
}

/// A slice of the typed coordinate and where it starts in the text, so an
/// error in one part points at the right place in the whole entry.
#[derive(Clone, Copy)]
struct Piece<'a> {
    at: usize,
    text: &'a str,
    /// The separator just in front of this piece, if any.
    before: Option<char>,
    /// The separator just after this piece, if any.
    after: Option<char>,
}

impl<'a> Piece<'a> {
    fn range(self) -> Range<usize> {
        self.at..self.at + self.text.len()
    }

    /// A syntax error at the separator in front of this piece: it starts a
    /// part the point has no room for. Every separator is one byte long.
    fn stray(self) -> EntryError {
        let separator = self.before.map(String::from).unwrap_or_default();
        EntryError::Syntax(self.at - 1..self.at, Unreadable::UnexpectedToken(separator))
    }

    /// Splits at each separator outside parentheses.
    fn split(self, separators: &[char]) -> Vec<Piece<'a>> {
        let mut pieces = Vec::new();
        let mut depth = 0i32;
        let mut from = 0;
        let mut before = self.before;
        for (i, c) in self.text.char_indices() {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                c if depth <= 0 && separators.contains(&c) => {
                    pieces.push(Piece {
                        at: self.at + from,
                        text: &self.text[from..i],
                        before,
                        after: Some(c),
                    });
                    from = i + c.len_utf8();
                    before = Some(c);
                }
                _ => {}
            }
        }
        pieces.push(Piece {
            at: self.at + from,
            text: &self.text[from..],
            before,
            after: self.after,
        });
        pieces
    }

    /// This piece, which must hold no top-level comma: a polar distance or a
    /// spherical angle takes no third part.
    fn alone(self) -> Result<Self, EntryError> {
        match self.split(&[',', ';'])[..] {
            [_, extra, ..] => Err(extra.stray()),
            _ => Ok(self),
        }
    }

    fn read(self, kind: EntryKind) -> Result<f64, EntryError> {
        if self.text.trim().is_empty() {
            return Err(self.empty());
        }
        read_entry(self.text, kind, true).map_err(|e| e.shifted(self.at))
    }

    /// An empty part (`10,20,`, `10<`, `,5`, `1,,2`): the error points at the
    /// separator that should not be there, the one after the gap when there
    /// is one, else the one in front of it.
    fn empty(self) -> EntryError {
        let end = self.at + self.text.len();
        let (range, separator) = match (self.after, self.before) {
            (Some(c), _) => (end..end + 1, c),
            (None, Some(c)) => (self.at - 1..self.at, c),
            // A piece with no separator on either side is the whole entry,
            // and an empty entry is caught before any part is read.
            (None, None) => return EntryError::Empty,
        };
        EntryError::Syntax(range, Unreadable::UnexpectedToken(separator.to_string()))
    }
}
