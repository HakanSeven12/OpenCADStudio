//! Named, formula-capable parameters stored per drawing.
//! Formulas are parsed locally so dependency cycles can be rejected before evaluation.

use std::collections::HashMap;
use std::fmt;
use std::ops::Range;

use ocs_expr::{
    eval_math, eval_scalar, tokenize, AngleMode, LexOptions, ParseOptions, ScalarEnv, TokKind,
};

pub use ocs_expr::{Expr, ExprKind, UnitTable};

/// Whether each parameter is a length or an angle, as far as its use tells
/// (see [`ParameterTable::kinds`]).
pub type ParameterKinds = HashMap<String, UnitTable>;

/// Everything that can go wrong parsing, defining, or resolving a
/// parameter. Every case is reported back to the caller (and, in later
/// stages, the UI) rather than panicking — matching this codebase's
/// established pattern of isolating a bad derived value instead of letting
/// it take down an unrelated computation (e.g. dangling-constraint handling
/// in `parametric_solve.rs`).
#[derive(Debug, Clone, PartialEq)]
pub enum ParamError {
    /// A formula's text doesn't parse. The `String` is a short, human-
    /// readable reason, not a machine-parseable code.
    Parse(String),
    /// Not a valid identifier, or collides with a builtin function name
    /// (`is_reserved_name`).
    InvalidName(String),
    /// Accepting this formula would close a circular reference right now.
    /// The path reads start-to-finish, e.g. `["a", "b", "a"]` for `a = b`,
    /// `b = a`.
    Cycle(Vec<String>),
    UnknownFunction(String),
    WrongArgCount {
        function: String,
        expected: usize,
        found: usize,
    },
    /// Raised by `resolve`/`resolve_all`, not `set` — a formula may
    /// legitimately reference a parameter that doesn't exist *yet* (order of
    /// definition shouldn't matter, mirroring a spreadsheet); this only
    /// surfaces once something actually tries to read the missing value.
    UndefinedReference(String),
    DivisionByZero,
}

impl fmt::Display for ParamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParamError::Parse(msg) => write!(f, "formula error: {msg}"),
            ParamError::InvalidName(name) => write!(f, "'{name}' is not a valid parameter name"),
            ParamError::Cycle(path) => write!(f, "circular reference: {}", path.join(" -> ")),
            ParamError::UnknownFunction(name) => write!(f, "unknown function '{name}'"),
            ParamError::WrongArgCount {
                function,
                expected,
                found,
            } => {
                write!(
                    f,
                    "{function}() expects {expected} argument(s), found {found}"
                )
            }
            ParamError::UndefinedReference(name) => write!(f, "'{name}' is not defined"),
            ParamError::DivisionByZero => write!(f, "division by zero"),
        }
    }
}

impl std::error::Error for ParamError {}

/// The builtin function set. It also supplies the reserved-word list that
/// `is_reserved_name` checks a parameter name against, so a formula
/// like `sqrt(x)` is never ambiguous between "call the builtin" and
/// "multiply by a parameter named sqrt".
const BUILTIN_FUNCTIONS: &[&str] = &["sqrt", "abs", "pow", "min", "max"];

pub fn is_reserved_name(name: &str) -> bool {
    BUILTIN_FUNCTIONS.contains(&name)
}

/// A valid parameter name: starts with a letter or underscore, followed by
/// letters, digits, or underscores.
pub fn is_valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_alphanumeric() || c == '_')
}

/// A dimensional constraint's literal or named driving value.
#[derive(Debug, Clone, PartialEq)]
pub enum DrivingValue {
    Literal(f64),
    Named(String),
}

impl DrivingValue {
    /// Resolves to a number: a literal resolves to itself (never fails); a
    /// named reference resolves through `table`, which can fail the same
    /// ways any [`ParameterTable::resolve`] call can (undefined reference,
    /// division by zero — a cycle should be unreachable here since `set`
    /// already refuses to create one).
    pub fn resolve(&self, table: &ParameterTable) -> Result<f64, ParamError> {
        match self {
            DrivingValue::Literal(value) => Ok(*value),
            DrivingValue::Named(name) => table.resolve(name),
        }
    }
}

impl From<f64> for DrivingValue {
    fn from(value: f64) -> Self {
        DrivingValue::Literal(value)
    }
}

fn call_builtin(name: &str, args: &[f64]) -> Result<f64, ParamError> {
    let expected = match name {
        "sqrt" | "abs" => 1,
        "pow" | "min" | "max" => 2,
        _ => return Err(ParamError::UnknownFunction(name.to_string())),
    };
    if args.len() != expected {
        return Err(ParamError::WrongArgCount {
            function: name.to_string(),
            expected,
            found: args.len(),
        });
    }
    eval_math(name, args, AngleMode::Radians)
        .map_err(|_| ParamError::UnknownFunction(name.to_string()))
}

/// Parses a formula's text into an [`Expr`], without evaluating or
/// resolving any reference. `ParameterTable::set` is the usual entry point;
/// exposed standalone so a UI stage can validate-as-you-type without
/// touching the table.
pub fn parse(source: &str) -> Result<Expr, ParamError> {
    ocs_expr::parse_expr(source, ParseOptions::PARAMETERS)
        .map_err(|err| ParamError::Parse(err.to_string()))
}

/// A formula as the user typed it, ready for [`ParameterTable::set`]: each
/// number with a unit becomes a number in the drawing's unit (`2m` is `2000`
/// in millimetres), an angle a number of degrees. `kind` is what the parameter
/// is, when its use tells; a unit of the other kind is refused.
pub fn typed_formula(source: &str, kind: Option<UnitTable>) -> Result<String, ParamError> {
    ocs_model::entities::entry::formula_in_drawing_units(source, kind)
        .map_err(|error| ParamError::Parse(error.to_string()))
}

/// The names that `expr` adds up, compares or scales by plain numbers, so
/// each is the same kind of value as `expr` itself: `gap` in `2 * gap + 5`.
/// A product or quotient of names (`n * pitch`) does not tell which is which.
fn same_kind_names<'a>(expr: &'a Expr, out: &mut Vec<&'a str>) {
    let has_names = |expr: &Expr| {
        let mut names = Vec::new();
        expr.collect_refs(&mut names);
        !names.is_empty()
    };
    match &expr.kind {
        ExprKind::Ident(name) | ExprKind::QuotedIdent(name) => out.push(name),
        ExprKind::Neg(a) => same_kind_names(a, out),
        ExprKind::Add(a, b) | ExprKind::Sub(a, b) => {
            same_kind_names(a, out);
            same_kind_names(b, out);
        }
        ExprKind::Mul(a, b) => match (has_names(a), has_names(b)) {
            (true, false) => same_kind_names(a, out),
            (false, true) => same_kind_names(b, out),
            _ => {}
        },
        ExprKind::Div(a, b) if !has_names(b) => same_kind_names(a, out),
        ExprKind::Call(name, args) if matches!(name.as_str(), "abs" | "min" | "max") => {
            args.iter().for_each(|arg| same_kind_names(arg, out));
        }
        _ => {}
    }
}

/// One named parameter: a name plus its formula, both the original typed
/// text (`source`, for redisplay/re-editing) and the parsed [`Expr`]
/// (`expr`, for evaluation).
#[derive(Debug, Clone, PartialEq)]
pub struct Parameter {
    pub name: String,
    pub source: String,
    pub expr: Expr,
}

/// Every named parameter for one document.
///
/// `parameters` is intentionally not `pub` (unlike the sibling
/// `ParametricConstraintSet::constraints`): this table's entire value is that
/// every stored formula is already known to be parse-valid and cycle-free,
/// an invariant only `set`/`remove` maintain. A direct external push could
/// silently violate it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParameterTable {
    parameters: Vec<Parameter>,
    /// The free-text description a parameter carries (the reference's
    /// Description column), by name.
    descriptions: HashMap<String, String>,
}

impl ParameterTable {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn description(&self, name: &str) -> &str {
        self.descriptions.get(name).map_or("", String::as_str)
    }

    /// Stores `description` for an existing parameter; an empty text clears it.
    pub fn set_description(&mut self, name: &str, description: &str) {
        if !self.contains(name) {
            return;
        }
        if description.trim().is_empty() {
            self.descriptions.remove(name);
        } else {
            self.descriptions
                .insert(name.to_string(), description.trim().to_string());
        }
    }

    pub fn is_empty(&self) -> bool {
        self.parameters.is_empty()
    }

    pub fn len(&self) -> usize {
        self.parameters.len()
    }

    /// Insertion order — the order parameters were first defined in, stable
    /// across edits to existing ones. The natural listing order for a
    /// future parameters panel.
    pub fn iter(&self) -> impl Iterator<Item = &Parameter> {
        self.parameters.iter()
    }

    pub fn get(&self, name: &str) -> Option<&Parameter> {
        self.parameters.iter().find(|p| p.name == name)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    fn index_of(&self, name: &str) -> Option<usize> {
        self.parameters.iter().position(|p| p.name == name)
    }

    /// Defines a new parameter or redefines an existing one's formula (one
    /// upsert operation — there is no separate "must not already exist"
    /// entry point; a future UI stage that wants add-vs-rename semantics can
    /// check `contains` itself first).
    ///
    /// Rejects an invalid or reserved identifier, malformed formula, or
    /// circular reference. A reference
    /// to a parameter that doesn't exist *yet* is not rejected (order of
    /// definition shouldn't matter, mirroring a spreadsheet); it only
    /// surfaces as [`ParamError::UndefinedReference`] when [`Self::resolve`]
    /// actually needs that value.
    pub fn set(&mut self, name: &str, source: &str) -> Result<(), ParamError> {
        if !is_valid_name(name) || is_reserved_name(name) {
            return Err(ParamError::InvalidName(name.to_string()));
        }
        self.bind_expression(name, source)
    }

    /// Bind a drawing-owned display name; quoted references can address names
    /// that are unsuitable as ordinary user-parameter identifiers.
    pub fn bind_expression(&mut self, name: &str, source: &str) -> Result<(), ParamError> {
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err(ParamError::InvalidName(name.into()));
        }
        let expr = parse(source)?;
        self.check_no_cycle(name, &expr)?;
        match self.index_of(name) {
            Some(i) => {
                self.parameters[i].source = source.to_string();
                self.parameters[i].expr = expr;
            }
            None => self.parameters.push(Parameter {
                name: name.to_string(),
                source: source.to_string(),
                expr,
            }),
        }
        Ok(())
    }

    /// Removes a parameter by name. Returns whether one was actually
    /// removed. Deliberately does not check whether another parameter's
    /// formula still references `name` — that becomes an
    /// [`ParamError::UndefinedReference`] for the referencing parameter the
    /// next time it's resolved, the same graceful-degradation treatment an
    /// unresolvable reference gets everywhere else in this module, rather
    /// than a special "can't delete, still in use" rule this stage doesn't
    /// need to invent (a future UI stage may still want to warn before
    /// deleting — that's a UI-layer decision, not a data-layer one).
    pub fn remove(&mut self, name: &str) -> bool {
        self.descriptions.remove(name);
        match self.index_of(name) {
            Some(i) => {
                self.parameters.remove(i);
                true
            }
            None => false,
        }
    }

    /// Would accepting `new_expr` as `name`'s formula close a circular
    /// reference right now? Walks the dependency graph from each of
    /// `new_expr`'s direct references, following each visited parameter's
    /// *existing* stored formula, looking for a path back to `name`. A
    /// reference to a name not currently in the table just terminates that
    /// branch — no cycle through something that doesn't exist yet.
    fn check_no_cycle(&self, name: &str, new_expr: &Expr) -> Result<(), ParamError> {
        let mut direct_refs = Vec::new();
        new_expr.collect_refs(&mut direct_refs);
        for start in &direct_refs {
            let mut visiting = Vec::new();
            if let Some(mut path) = self.find_path(start, name, &mut visiting) {
                let mut full = vec![name.to_string()];
                full.append(&mut path);
                return Err(ParamError::Cycle(full));
            }
        }
        Ok(())
    }

    pub fn depends_on(&self, source: &str, name: &str) -> bool {
        self.find_path(source, name, &mut Vec::new()).is_some()
    }

    /// Depth-first search from `current` to `target`, following each
    /// visited parameter's existing formula's references. Returns the path
    /// (starting with `current`) if `target` is reachable.
    fn find_path(
        &self,
        current: &str,
        target: &str,
        visiting: &mut Vec<String>,
    ) -> Option<Vec<String>> {
        if current == target {
            return Some(vec![current.to_string()]);
        }
        if visiting.iter().any(|v| v == current) {
            // A cycle that doesn't involve `target` shouldn't be reachable
            // (`set` refuses to create one), but bail out rather than loop
            // forever if that invariant is ever violated some other way
            // (e.g. a foreign/hand-edited file deserialized straight into a
            // table without going through `set`).
            return None;
        }
        let param = self.get(current)?;
        visiting.push(current.to_string());
        let mut refs = Vec::new();
        param.expr.collect_refs(&mut refs);
        for r in &refs {
            if let Some(mut rest) = self.find_path(r, target, visiting) {
                let mut path = vec![current.to_string()];
                path.append(&mut rest);
                visiting.pop();
                return Some(path);
            }
        }
        visiting.pop();
        None
    }

    /// Resolves one parameter's numeric value and dependency chain using a
    /// fresh memo cache.
    pub fn resolve(&self, name: &str) -> Result<f64, ParamError> {
        let mut cache = HashMap::new();
        let mut stack = Vec::new();
        self.resolve_inner(name, &mut cache, &mut stack)
    }

    /// Evaluate an expression in this table's existing, cycle-checked namespace.
    pub fn evaluate_expression(&self, source: &str) -> Result<f64, ParamError> {
        let expr = parse(source)?;
        self.eval(&expr, &mut HashMap::new(), &mut Vec::new())
    }

    /// Resolves every parameter, isolating a failure to just the parameters
    /// it actually affects rather than aborting the whole table — the same
    /// don't-let-one-bad-item-take-down-everything-else treatment this
    /// codebase already gives dangling constraints and similar derived-data
    /// failures elsewhere.
    pub fn resolve_all(&self) -> HashMap<String, Result<f64, ParamError>> {
        let mut out = HashMap::with_capacity(self.parameters.len());
        for param in &self.parameters {
            out.insert(param.name.clone(), self.resolve(&param.name));
        }
        out
    }

    /// Which parameters are lengths and which are angles. A parameter itself
    /// is a plain number: the kind comes from what reads it. `driven` lists
    /// the direct readers (a distance or an angle constraint), and a formula
    /// passes its kind on to the names it adds up, so `width` is a length when
    /// `d1 = width / 2` drives a distance. A parameter that is read both ways
    /// has no kind.
    pub fn kinds(&self, driven: impl IntoIterator<Item = (String, UnitTable)>) -> ParameterKinds {
        // `None` marks a name read both ways.
        let mut kinds: HashMap<String, Option<UnitTable>> = HashMap::new();
        let mut pending: Vec<(String, UnitTable)> = driven.into_iter().collect();
        while let Some((name, kind)) = pending.pop() {
            match kinds.get(&name) {
                None => kinds.insert(name.clone(), Some(kind)),
                Some(Some(known)) if *known != kind => kinds.insert(name.clone(), None),
                // Nothing new to pass on, which also ends a cycle.
                Some(_) => continue,
            };
            if let Some(parameter) = self.get(&name) {
                let mut names = Vec::new();
                same_kind_names(&parameter.expr, &mut names);
                pending.extend(names.into_iter().map(|name| (name.to_string(), kind)));
            }
        }
        kinds
            .into_iter()
            .filter_map(|(name, kind)| Some((name, kind?)))
            .collect()
    }

    fn resolve_inner(
        &self,
        name: &str,
        cache: &mut HashMap<String, f64>,
        stack: &mut Vec<String>,
    ) -> Result<f64, ParamError> {
        if let Some(v) = cache.get(name) {
            return Ok(*v);
        }
        if stack.iter().any(|s| s == name) {
            // Defense in depth only — `set` already refuses to create a
            // cycle; see `find_path`'s doc comment for how one could still
            // end up here.
            let mut cyc = stack.clone();
            cyc.push(name.to_string());
            return Err(ParamError::Cycle(cyc));
        }
        let param = self
            .get(name)
            .ok_or_else(|| ParamError::UndefinedReference(name.to_string()))?;
        stack.push(name.to_string());
        let value = self.eval(&param.expr, cache, stack)?;
        stack.pop();
        cache.insert(name.to_string(), value);
        Ok(value)
    }

    fn eval(
        &self,
        expr: &Expr,
        cache: &mut HashMap<String, f64>,
        stack: &mut Vec<String>,
    ) -> Result<f64, ParamError> {
        struct ParamEvalEnv<'a> {
            table: &'a ParameterTable,
            cache: &'a mut HashMap<String, f64>,
            stack: &'a mut Vec<String>,
        }

        impl ScalarEnv for ParamEvalEnv<'_> {
            type Error = ParamError;

            fn resolve_ident(
                &mut self,
                name: &str,
                _span: Range<usize>,
            ) -> Result<f64, ParamError> {
                self.table.resolve_inner(name, self.cache, self.stack)
            }

            fn eval_call(
                &mut self,
                name: &str,
                args: &[Expr],
                _span: Range<usize>,
            ) -> Result<f64, ParamError> {
                let mut values = Vec::with_capacity(args.len());
                for arg in args {
                    values.push(eval_scalar(arg, self)?);
                }
                call_builtin(name, &values)
            }

            fn div_by_zero(&mut self, _lhs: f64, _span: Range<usize>) -> Result<f64, ParamError> {
                Err(ParamError::DivisionByZero)
            }

            fn unsupported(&mut self, _expr: &Expr) -> ParamError {
                ParamError::Parse("unsupported expression".to_string())
            }
        }

        let mut env = ParamEvalEnv {
            table: self,
            cache,
            stack,
        };
        eval_scalar(expr, &mut env)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_arithmetic_with_ordinary_precedence() {
        // 2 + 3 * 4 == 14, not 20 -- proves * binds tighter than +.
        assert_eq!(eval_literal("2 + 3 * 4"), 14.0);
        // (2 + 3) * 4 == 20 -- parens override precedence.
        assert_eq!(eval_literal("(2 + 3) * 4"), 20.0);
        // 2 ^ 3 ^ 2 == 2 ^ (3 ^ 2) == 512 -- right-associative power.
        assert_eq!(eval_literal("2 ^ 3 ^ 2"), 512.0);
        // Unary minus binds tighter than power's left operand is *read*,
        // but -2^2 must still equal -(2^2) = -4 under this grammar (unary
        // parses before power), matching common calculator convention.
        assert_eq!(eval_literal("-2^2"), -4.0);
        assert_eq!(eval_literal("2^-2"), 0.25);
        assert_eq!(eval_literal("10 / 4"), 2.5);
        assert_eq!(eval_literal("-(3 + 4)"), -7.0);
    }

    fn eval_literal(src: &str) -> f64 {
        let table = ParameterTable::new();
        let expr = parse(src).unwrap_or_else(|e| panic!("parse '{src}': {e}"));
        table
            .eval(&expr, &mut HashMap::new(), &mut Vec::new())
            .unwrap_or_else(|e| panic!("eval '{src}': {e}"))
    }

    #[test]
    fn parses_scientific_notation() {
        assert_eq!(eval_literal("1e3"), 1000.0);
        assert_eq!(eval_literal("1.5e-2"), 0.015);
    }

    #[test]
    fn rejects_malformed_formulas() {
        assert!(matches!(parse(""), Err(ParamError::Parse(_))));
        assert!(matches!(parse("1 +"), Err(ParamError::Parse(_))));
        assert!(matches!(parse("(1 + 2"), Err(ParamError::Parse(_))));
        assert!(matches!(parse("1 2"), Err(ParamError::Parse(_))));
        assert!(matches!(parse("1 @ 2"), Err(ParamError::Parse(_))));
    }

    #[test]
    fn builtin_functions_evaluate_and_check_arity() {
        assert_eq!(eval_literal("sqrt(16)"), 4.0);
        assert_eq!(eval_literal("abs(-5)"), 5.0);
        assert_eq!(eval_literal("min(3, 7)"), 3.0);
        assert_eq!(eval_literal("max(3, 7)"), 7.0);
        assert_eq!(eval_literal("pow(2, 10)"), 1024.0);

        let table = ParameterTable::new();
        let expr = parse("sqrt(1, 2)").unwrap();
        let err = table
            .eval(&expr, &mut HashMap::new(), &mut Vec::new())
            .unwrap_err();
        assert_eq!(
            err,
            ParamError::WrongArgCount {
                function: "sqrt".to_string(),
                expected: 1,
                found: 2
            }
        );

        let expr = parse("bogus(1)").unwrap();
        let err = table
            .eval(&expr, &mut HashMap::new(), &mut Vec::new())
            .unwrap_err();
        assert_eq!(err, ParamError::UnknownFunction("bogus".to_string()));
    }

    #[test]
    fn division_by_zero_is_reported_not_panicked() {
        let table = ParameterTable::new();
        let expr = parse("1 / 0").unwrap();
        assert_eq!(
            table.eval(&expr, &mut HashMap::new(), &mut Vec::new()),
            Err(ParamError::DivisionByZero)
        );
    }

    #[test]
    fn set_rejects_invalid_and_reserved_names() {
        let mut table = ParameterTable::new();
        assert!(matches!(
            table.set("2bad", "1"),
            Err(ParamError::InvalidName(_))
        ));
        assert!(matches!(
            table.set("has space", "1"),
            Err(ParamError::InvalidName(_))
        ));
        assert!(matches!(
            table.set("", "1"),
            Err(ParamError::InvalidName(_))
        ));
        assert!(matches!(
            table.set("sqrt", "1"),
            Err(ParamError::InvalidName(_))
        ));
        assert!(table.set("_valid1", "1").is_ok());
    }

    #[test]
    fn a_literal_parameter_resolves_to_its_number() {
        let mut table = ParameterTable::new();
        table.set("plate_len", "42.5").unwrap();
        assert_eq!(table.resolve("plate_len"), Ok(42.5));
    }

    #[test]
    fn a_formula_resolves_through_a_reference_chain() {
        let mut table = ParameterTable::new();
        table.set("hole_dia", "5").unwrap();
        table.set("hole_spacing", "2 * hole_dia + 1.5").unwrap();
        table.set("row_span", "3 * hole_spacing").unwrap();
        assert_eq!(table.resolve("hole_spacing"), Ok(11.5));
        assert_eq!(table.resolve("row_span"), Ok(34.5));
    }

    #[test]
    fn resolving_an_undefined_reference_reports_which_name_is_missing() {
        let mut table = ParameterTable::new();
        table.set("a", "b + 1").unwrap();
        assert_eq!(
            table.resolve("a"),
            Err(ParamError::UndefinedReference("b".to_string()))
        );
    }

    #[test]
    fn set_rejects_a_direct_self_reference() {
        let mut table = ParameterTable::new();
        let err = table.set("a", "a + 1").unwrap_err();
        assert!(matches!(err, ParamError::Cycle(_)));
        assert!(
            !table.contains("a"),
            "a rejected formula must not be stored"
        );
    }

    #[test]
    fn set_rejects_an_indirect_cycle_at_the_definition_that_closes_it() {
        let mut table = ParameterTable::new();
        table.set("a", "b").unwrap();
        // b doesn't exist yet -- not a cycle, a is just unresolved for now.
        assert_eq!(
            table.resolve("a"),
            Err(ParamError::UndefinedReference("b".to_string()))
        );
        // Defining b = a closes the loop right here and must be rejected,
        // leaving b undefined rather than silently accepted.
        let err = table.set("b", "a").unwrap_err();
        assert!(matches!(err, ParamError::Cycle(_)));
        assert!(!table.contains("b"));
        // a's formula (still "b") is untouched -- it stays unresolved, not
        // corrupted by the rejected attempt.
        assert_eq!(
            table.resolve("a"),
            Err(ParamError::UndefinedReference("b".to_string()))
        );
    }

    #[test]
    fn set_allows_redefining_an_existing_parameter_to_break_a_would_be_cycle() {
        let mut table = ParameterTable::new();
        table.set("a", "1").unwrap();
        table.set("b", "a + 1").unwrap();
        // Redefining a in terms of b must be rejected (a <- b <- a)...
        assert!(table.set("a", "b + 1").is_err());
        // ...but redefining a to something unrelated is always fine.
        table.set("a", "5").unwrap();
        assert_eq!(table.resolve("a"), Ok(5.0));
        assert_eq!(table.resolve("b"), Ok(6.0));
    }

    #[test]
    fn resolve_all_isolates_a_failure_to_the_affected_parameters_only() {
        let mut table = ParameterTable::new();
        table.set("good", "10").unwrap();
        table.set("bad", "missing + 1").unwrap();
        table.set("depends_on_bad", "bad * 2").unwrap();

        let results = table.resolve_all();
        assert_eq!(results.get("good"), Some(&Ok(10.0)));
        assert_eq!(
            results.get("bad"),
            Some(&Err(ParamError::UndefinedReference("missing".to_string())))
        );
        assert_eq!(
            results.get("depends_on_bad"),
            Some(&Err(ParamError::UndefinedReference("missing".to_string())))
        );
    }

    #[test]
    fn remove_drops_a_parameter_and_leaves_dependents_undefined_not_panicking() {
        let mut table = ParameterTable::new();
        table.set("a", "1").unwrap();
        table.set("b", "a + 1").unwrap();
        assert!(table.remove("a"));
        assert!(
            !table.remove("a"),
            "removing an already-removed name reports false"
        );
        assert_eq!(
            table.resolve("b"),
            Err(ParamError::UndefinedReference("a".to_string()))
        );
    }

    #[test]
    fn set_upserts_an_existing_parameters_formula() {
        let mut table = ParameterTable::new();
        table.set("a", "1").unwrap();
        table.set("a", "2").unwrap();
        assert_eq!(table.len(), 1, "redefining must not create a second entry");
        assert_eq!(table.resolve("a"), Ok(2.0));
    }

    #[test]
    fn a_kind_passes_through_formulas_to_the_names_that_share_it() {
        let mut table = ParameterTable::new();
        for (name, source) in [
            ("d1", "width/2 - max(gap, 3)"),
            ("width", "base*2"),
            ("base", "100"),
            ("gap", "5"),
            ("d2", "n*pitch"),
            ("n", "3"),
            ("pitch", "20"),
            ("d3", "run/steps"),
            ("run", "90"),
            ("steps", "6"),
            ("free", "1"),
        ] {
            table.set(name, source).unwrap();
        }
        let length = |name: &str| (name.to_string(), UnitTable::Length);
        let kinds = table.kinds([length("d1"), length("d2"), length("d3")]);
        for name in ["d1", "width", "base", "gap", "d2"] {
            assert_eq!(kinds.get(name), Some(&UnitTable::Length), "{name}");
        }
        for name in ["n", "pitch", "run", "steps", "free"] {
            assert_eq!(kinds.get(name), None, "{name}");
        }
        // Read as an angle too: neither it nor what it is made of has a kind.
        let both = table.kinds([length("d1"), ("width".to_string(), UnitTable::Angle)]);
        assert_eq!(both.get("width"), None);
        assert_eq!(both.get("base"), None);
        assert_eq!(both.get("gap"), Some(&UnitTable::Length));
    }

    #[test]
    fn iter_preserves_insertion_order_across_redefinitions() {
        let mut table = ParameterTable::new();
        table.set("z", "1").unwrap();
        table.set("a", "2").unwrap();
        table.set("z", "3").unwrap(); // redefine, should not move to the end
        let names: Vec<&str> = table.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["z", "a"]);
    }
}

/// Rewrite only reference tokens, retaining whitespace, numeric spelling and
/// function calls. Uses the same lexer/parser as evaluation.
pub fn rename_reference(source: &str, old: &str, new: &str) -> Result<String, ParamError> {
    rename_references(source, &[(old, new)])
}

/// Apply a batch rename simultaneously (including exchanging two names).
pub fn rename_references(source: &str, names: &[(&str, &str)]) -> Result<String, ParamError> {
    parse(source)?;
    let tokens =
        tokenize(source, LexOptions::PARAMETERS).map_err(|e| ParamError::Parse(e.to_string()))?;
    let mut result = String::new();
    let mut cursor = 0;
    for (index, token) in tokens.iter().enumerate() {
        let (name, quoted) = match &token.kind {
            TokKind::QuotedIdent(name) => (name, true),
            TokKind::Ident(name)
                if !matches!(
                    tokens.get(index + 1).map(|t| &t.kind),
                    Some(TokKind::LParen)
                ) =>
            {
                (name, false)
            }
            _ => continue,
        };
        let Some(&(_, new)) = names.iter().find(|(old, _)| name.as_str() == *old) else {
            continue;
        };
        result.push_str(&source[cursor..token.span.start]);
        if quoted || !is_valid_name(new) || is_reserved_name(new) {
            result.push('`');
            result.push_str(&new.replace('`', "``"));
            result.push('`');
        } else {
            result.push_str(new);
        }
        cursor = token.span.end;
    }
    result.push_str(&source[cursor..]);
    parse(&result)?;
    Ok(result)
}

#[cfg(test)]
mod quoted_reference_tests {
    use super::*;
    #[test]
    fn quoted_formula_references_use_existing_cycle_and_domain_checks() {
        let mut table = ParameterTable::new();
        table.bind_expression("A`B", "3").unwrap();
        assert_eq!(table.evaluate_expression("`A``B`*2").unwrap(), 6.);
        assert!(table.bind_expression("A`B", "`A``B`+1").is_err());
        assert!(table.set("Bad name", "1").is_err());
        assert_eq!(
            rename_reference("max(e3,1e3) + e30", "e3", "max").unwrap(),
            "max(`max`,1e3) + e30"
        );
        assert_eq!(
            rename_reference("max(`max`, 2)", "max", "New name").unwrap(),
            "max(`New name`, 2)"
        );
        for bad in ["`", "``", "`a`b", "`a\n`"] {
            assert!(parse(bad).is_err());
        }
    }

    #[test]
    fn batch_rename_exchanges_names_in_one_pass() {
        assert_eq!(
            rename_references("a + 2 * `b`", &[("a", "b"), ("b", "a")]).unwrap(),
            "b + 2 * `a`"
        );
    }
}
