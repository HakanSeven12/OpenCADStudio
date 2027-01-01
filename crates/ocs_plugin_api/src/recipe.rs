// The recipe dialect (API v54, stage S04): the plan a plugin declares for a
// command the host runs on resident data.
//
// A recipe rides the `recipe` key of a command whose kind is `Recipe`
// (plan 6.6), in the `commands` list of one plugin's declarations:
//
// { "dialect": "recipe@1", "steps": [
//     { "op": "SetWhere", "kind": "alignment", "ref": "$args.alignment",
//       "expected_rev": "$args.alignment_rev",
//       "where": { "path": "/gradient_points/station",
//                  "gte": "$args.from", "lte": "$args.to" },
//       "set": { "path": "grade", "value": "$args.grade" }, "row_cap": 10000 },
//     { "op": "Create", "kind": "cogo_point", "params": { } },
//     { "op": "Delete", "ref": "$steps.1.ref", "expected_rev": "$steps.1.rev" } ] }
//
// The values are literals, argument references (`$args.NAME`) and references
// to a declared result of an earlier step (`$steps.N.FIELD`, where only a
// `Create` step declares one — the summary its apply answers: `ref`, `kind`
// and `rev`). Arithmetic expressions are deferred (DR-E7). A reference is a
// JSON string in that form and is resolved wherever it stands, so a nested
// row value can carry one.
//
// The boundary's rules hold by construction: the source stays within 64 KiB
// and 256 steps (`MAX_RECIPE_SOURCE_BYTES`, `MAX_RECIPE_STEPS`), a step's
// affected-row cap is 10,000 when the declaration omits it and a declared cap
// may only lower it (`DEFAULT_RECIPE_ROW_CAP`), and a selector compares rows
// the page filters compare. Numeric arrays inside a recipe's values carry no
// list cap of their own: the recipe is manifest source, not a wire frame — a
// resolved step produces op items the host registry already caps, and those
// caps bound what crosses.
//
// The host parses a recipe through `Recipe::parse` when the declarations
// arrive, validates it against its own kind registry and field catalog at
// registration (the declared kinds, the capabilities, the paths), and its
// executor runs the steps through the same registry validation, capabilities
// and provider operations as direct requests. Nothing here names host
// geometry: the types across are JSON values and the numbers the ops already
// take, so the boundary's no-new-geometry rule holds by construction.

use serde_json::{json, Map, Value};

// ---------------------------------------------------------------- the caps

/// The dialect tag a recipe carries under its `dialect` key.
pub const RECIPE_DIALECT: &str = "recipe@1";

/// The most steps one recipe may carry (the boundary's caps: 256 recipe
/// steps). Registration refuses more, and the builder refuses more too.
pub const MAX_RECIPE_STEPS: usize = 256;

/// The rows one recipe step affects when its declaration names no row cap
/// (the boundary's caps: the recipe row cap 10,000 per step). A declared cap
/// must be at most this; registration and the run refuse higher.
pub const DEFAULT_RECIPE_ROW_CAP: u64 = 10_000;

/// The most bytes the recipe's JSON source may carry (the boundary's caps: a
/// recipe at 64 KiB as source).
pub const MAX_RECIPE_SOURCE_BYTES: usize = 64 * 1024;

// ------------------------------------------------------------- the values

/// The field a `$steps.N` reference names of the result its step declared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecipeResultField {
    /// `$steps.N.ref` — the created object's reference.
    Ref,
    /// `$steps.N.kind` — the kind the creating step named.
    Kind,
    /// `$steps.N.rev` — the revision the creating step's summary answered.
    Rev,
}

impl RecipeResultField {
    /// The field name the dialect spells it as.
    pub fn as_str(self) -> &'static str {
        match self {
            RecipeResultField::Ref => "ref",
            RecipeResultField::Kind => "kind",
            RecipeResultField::Rev => "rev",
        }
    }

    /// Reads the field name of one `$steps.N.FIELD` tail. `None` answers a
    /// tail the dialect does not declare.
    #[allow(clippy::should_implement_trait)] // reason: public plugin interface
    pub fn from_str(text: &str) -> Option<Self> {
        match text {
            "ref" => Some(RecipeResultField::Ref),
            "kind" => Some(RecipeResultField::Kind),
            "rev" => Some(RecipeResultField::Rev),
            _ => None,
        }
    }
}

/// One value a recipe carries: a literal, an argument reference or a
/// reference to an earlier step's declared result, recursively over objects
/// and lists. A JSON string in the reference form is a reference wherever it
/// stands, so the row value of an `InsertRows` step can carry argument
/// references inside (`{"from": "$args.from"}`), the way the plan's example
/// writes it. A string that must begin with `$args.` or `$steps.` carries no
/// literal-escape form: such a text is a reference, and must name one the
/// schema or the steps actually declare.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecipeValue {
    /// The JSON value as the declaration wrote it; the walk has already
    /// lifted every reference one of its strings carried.
    Literal(Value),
    /// `$args.NAME`.
    Arg(String),
    /// `$steps.N.FIELD`.
    Step {
        step: usize,
        field: RecipeResultField,
    },
    /// A JSON object of recipe values, in declaration order.
    Record(Vec<(String, RecipeValue)>),
    /// A JSON list of recipe values.
    List(Vec<RecipeValue>),
}

impl RecipeValue {
    /// Whether any value in the tree references a step's declared result.
    /// The row forms' own values resolve from the arguments only, because
    /// their selectors resolve before any step applies.
    pub fn references_steps(&self) -> bool {
        match self {
            RecipeValue::Literal(_) => false,
            RecipeValue::Arg(_) => false,
            RecipeValue::Step { .. } => true,
            RecipeValue::Record(entry) => entry.iter().any(|(_, value)| value.references_steps()),
            RecipeValue::List(items) => items.iter().any(|value| value.references_steps()),
        }
    }

    /// `$args.NAME`, the way a plugin writes one.
    pub fn arg(name: impl Into<String>) -> Self {
        RecipeValue::Arg(name.into())
    }

    /// `$steps.N.FIELD`.
    pub fn step_result(step: usize, field: RecipeResultField) -> Self {
        RecipeValue::Step { step, field }
    }

    /// Reads one value out of the declaration, walking the object and list
    /// levels. `arg_names` every argument name the command's input schema
    /// declares; `declares_result` answers whether the zero-based step N,
    /// which must be earlier than `index`, declared a result.
    pub fn from_declaration(
        value: &Value,
        index: usize,
        arg_names: &[(String, String)],
        declares_result: &dyn Fn(usize) -> bool,
    ) -> Result<Self, String> {
        let inner = |member: &Value| {
            RecipeValue::from_declaration(member, index, arg_names, declares_result)
        };
        match value {
            Value::String(text) => {
                RecipeValue::reference_text(text, index, arg_names, declares_result)
            }
            Value::Object(map) => {
                let mut record = Vec::with_capacity(map.len());
                for (key, member) in map {
                    record.push((key.to_owned(), inner(member)?));
                }
                Ok(RecipeValue::Record(record))
            }
            Value::Array(items) => {
                let mut list = Vec::with_capacity(items.len());
                for item in items {
                    list.push(inner(item)?);
                }
                Ok(RecipeValue::List(list))
            }
            other => Ok(RecipeValue::Literal(other.clone())),
        }
    }

    /// The reference a JSON string carries. The forms are `$args.NAME` and
    /// `$steps.N.FIELD`; any other text stays a literal string.
    fn reference_text(
        text: &str,
        index: usize,
        arg_names: &[(String, String)],
        declares_result: &dyn Fn(usize) -> bool,
    ) -> Result<Self, String> {
        if let Some(name) = text.strip_prefix("$args.") {
            if name.is_empty() {
                return Err(
                    "a $args reference names the argument after \"$args.\"; an empty name \
                     references nothing"
                        .to_owned(),
                );
            }
            RecipeValue::check_arg_name(name, arg_names)?;
            return Ok(RecipeValue::Arg(name.to_owned()));
        }
        if let Some(tail) = text.strip_prefix("$steps.") {
            return RecipeValue::step_reference(tail, index, declares_result);
        }
        Ok(RecipeValue::Literal(Value::String(text.to_owned())))
    }

    /// `$steps.N.FIELD`: N zero-based, earlier, a step that declares a result.
    fn step_reference(
        tail: &str,
        index: usize,
        declares_result: &dyn Fn(usize) -> bool,
    ) -> Result<Self, String> {
        let (number, field) = tail.split_once('.').ok_or_else(|| {
            format!(
                "$steps.{tail:?} names no result field; a reference is $steps.N.{} with N \
                 the zero-based index of an earlier step and one of ref, kind or rev",
                RecipeResultField::Ref.as_str()
            )
        })?;
        let number: usize = number.parse().map_err(|_| {
            format!(
                "$steps.{tail:?} names no step index; N is the zero-based index of an \
                 earlier step"
            )
        })?;
        let field = RecipeResultField::from_str(field).ok_or_else(|| {
            format!("$steps.{number}.{field:?} names a result field the dialect does not declare")
        })?;
        if number >= index {
            return Err(format!(
                "$steps.{number}.{} names step {number}, which is step {index} of this \
                 recipe or later; a reference names the declared result of an earlier step",
                field.as_str()
            ));
        }
        if !declares_result(number) {
            return Err(format!(
                "$steps.{number}.{} names no declared result; step {number} declares none, \
                 and only the result a Create step answers is addressable",
                field.as_str()
            ));
        }
        Ok(RecipeValue::Step {
            step: number,
            field,
        })
    }

    /// `Ok` when the schema declares the argument's name; comparisons ignore
    /// letter case over all letters.
    fn check_arg_name(name: &str, arg_names: &[(String, String)]) -> Result<(), String> {
        let upper = name.to_uppercase();
        if arg_names
            .iter()
            .any(|(_, declared_upper)| *declared_upper == upper)
        {
            return Ok(());
        }
        Err(format!(
            "$args.{name:?} is not an argument the command's input schema declares; \
             a recipe references only the arguments its own schema carries"
        ))
    }

    /// The value as the declaration's JSON carries it.
    pub fn to_json(&self) -> Value {
        match self {
            RecipeValue::Literal(value) => value.clone(),
            RecipeValue::Arg(name) => json!(format!("$args.{name}")),
            RecipeValue::Step { step, field } => {
                json!(format!("$steps.{}.{}", step, field.as_str()))
            }
            RecipeValue::Record(entry) => {
                let mut map = Map::new();
                for (key, value) in entry {
                    map.insert(key.to_owned(), value.to_json());
                }
                Value::Object(map)
            }
            RecipeValue::List(items) => {
                Value::Array(items.iter().map(|value| value.to_json()).collect())
            }
        }
    }

    /// Resolves one value at run time: every `$args.NAME` reads the validated
    /// arguments, every `$steps.N.FIELD` the earlier step's declared result
    /// through `results`. An argument name matches in any letter case; a
    /// reference the arguments or the steps do not carry is a run-time
    /// refusal (`Err`).
    pub fn resolve(
        &self,
        args: &Map<String, Value>,
        results: &dyn Fn(usize, RecipeResultField) -> Option<Value>,
    ) -> Result<Value, String> {
        let inner = |value: &Self| value.resolve(args, results);
        match self {
            RecipeValue::Literal(value) => Ok(value.clone()),
            RecipeValue::Arg(name) => {
                let upper = name.to_uppercase();
                args.iter()
                    .find(|(declared, _)| declared.to_uppercase() == upper)
                    .map(|(_, value)| value.clone())
                    .ok_or_else(|| {
                        format!(
                            "the arguments carry no {name:?} the recipe references; the \
                             command's input schema declares it, so the caller did not \
                             send it"
                        )
                    })
            }
            RecipeValue::Step { step, field } => results(*step, *field).ok_or_else(|| {
                format!(
                    "step {step} of the recipe carries no declared result; the recipe \
                     cannot read $steps.{step}.{}",
                    field.as_str()
                )
            }),
            RecipeValue::Record(entry) => {
                let mut map = Map::with_capacity(entry.len());
                for (key, value) in entry {
                    map.insert(key.to_owned(), inner(value)?);
                }
                Ok(Value::Object(map))
            }
            RecipeValue::List(items) => {
                let mut list = Vec::with_capacity(items.len());
                for value in items {
                    list.push(inner(value)?);
                }
                Ok(Value::Array(list))
            }
        }
    }
}

// ------------------------------------------------------- addresses, revs

/// The object a mutating step addresses. A recipe addresses only objects
/// passed in as arguments or produced by an earlier step (P21), so there are
/// exactly these two forms; a literal handle text addresses nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecipeAddress {
    /// `$args.NAME`.
    Arg(String),
    /// The declared result of the earlier step N (`$steps.N.ref`).
    Step(usize),
}

impl RecipeAddress {
    /// The address as the declaration spells it.
    pub fn to_json(&self) -> Value {
        match self {
            RecipeAddress::Arg(name) => json!(format!("$args.{name}")),
            RecipeAddress::Step(step) => json!(format!("$steps.{step}.ref")),
        }
    }
}

/// The expected revision of one mutating step's target. Existing objects use
/// their pre-recipe revision in every step; a created object uses its
/// declared step result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecipeExpectedRev {
    /// `$args.NAME`.
    Arg(String),
    /// The declared result of the earlier step N (`$steps.N.rev`).
    Step(usize),
    /// A revision the declaration wrote as its own value.
    Literal(u64),
}

impl RecipeExpectedRev {
    /// The revision as the declaration spells it.
    pub fn to_json(self) -> Value {
        match self {
            RecipeExpectedRev::Arg(name) => json!(format!("$args.{name}")),
            RecipeExpectedRev::Step(step) => json!(format!("$steps.{step}.rev")),
            RecipeExpectedRev::Literal(rev) => json!(rev),
        }
    }

    /// The revision's value at run time: the argument's number, the literal,
    /// or the created step's declared result through `results`.
    pub fn value(
        &self,
        args: &Map<String, Value>,
        results: &dyn Fn(usize, RecipeResultField) -> Option<Value>,
    ) -> Result<Value, String> {
        match self {
            RecipeExpectedRev::Arg(name) => RecipeValue::arg(name.clone()).resolve(args, results),
            RecipeExpectedRev::Literal(rev) => Ok(json!(rev)),
            RecipeExpectedRev::Step(step) => {
                results(*step, RecipeResultField::Rev).ok_or_else(|| {
                    format!(
                        "step {step} of the recipe carries no declared result; the recipe \
                     cannot read $steps.{step}.rev"
                    )
                })
            }
        }
    }
}

// ------------------------------------------------------------ where, set

/// The selector a recipe resolves rows with: the field, and the comparisons
/// that must all hold, the way the page filters compare (equals, at least,
/// at most — `eq`, `gte`, `lte` as a recipe names them). The field is JSON
/// pointer text into the row, exactly as the reads name their filters'
/// fields — the empty pointer names the row's own value, the form a scalar
/// row collection such as the point group's member list takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecipeWhere {
    /// The field the comparisons see; a JSON pointer into the row (`""`
    /// names the row itself).
    pub path: String,
    /// Equal.
    pub eq: Option<RecipeValue>,
    /// At least.
    pub gte: Option<RecipeValue>,
    /// At most.
    pub lte: Option<RecipeValue>,
}

impl RecipeWhere {
    /// Reads one where mapping out of the declaration.
    pub fn parse_declared(
        value: &Value,
        index: usize,
        arg_names: &[(String, String)],
        declares_result: &dyn Fn(usize) -> bool,
    ) -> Result<Self, String> {
        let map = value
            .as_object()
            .ok_or_else(|| "\"where\" is an object with \"path\" and the comparisons".to_owned())?;
        let unknown = map
            .keys()
            .find(|key| !matches!(key.as_str(), "path" | "eq" | "gte" | "lte"));
        if let Some(key) = unknown {
            return Err(format!(
                "a where takes no keys but \"path\", \"eq\", \"gte\" and \"lte\"; it \
                 names {key:?}"
            ));
        }
        let path = match map.get("path").and_then(Value::as_str) {
            Some(path) if path.is_empty() || path.starts_with('/') => path.to_owned(),
            Some(other) => {
                return Err(format!(
                    "a where's \"path\" is JSON pointer text into the row (\"\" names \
                     the row itself), not {other:?}"
                ))
            }
            None => return Err("a where names the row field it selects through".to_owned()),
        };
        let mut select = RecipeWhere {
            path,
            eq: None,
            gte: None,
            lte: None,
        };
        for (key, slot) in [
            ("eq", &mut select.eq),
            ("gte", &mut select.gte),
            ("lte", &mut select.lte),
        ] {
            if let Some(value) = map.get(key).filter(|value| !value.is_null()) {
                *slot = Some(RecipeValue::from_declaration(
                    value,
                    index,
                    arg_names,
                    declares_result,
                )?);
            }
        }
        if select.eq.is_none() && select.gte.is_none() && select.lte.is_none() {
            return Err("a where names at least one comparison (eq, gte, lte)".to_owned());
        }
        Ok(select)
    }

    /// The selector as the declaration spells it.
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("path".to_owned(), json!(self.path));
        if let Some(eq) = &self.eq {
            map.insert("eq".to_owned(), eq.to_json());
        }
        if let Some(gte) = &self.gte {
            map.insert("gte".to_owned(), gte.to_json());
        }
        if let Some(lte) = &self.lte {
            map.insert("lte".to_owned(), lte.to_json());
        }
        Value::Object(map)
    }
}

/// The value a `SetWhere` step writes on each matched row: a path relative to
/// the row (the plan's `"grade"`; the pointer form `"/grade"` takes the same
/// meaning) and the value it writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecipeSet {
    /// The row-relative field the set writes, as the declaration spells it.
    pub path: String,
    /// The value the set writes, literal or reference.
    pub value: RecipeValue,
}

impl RecipeSet {
    /// Reads one set mapping out of the declaration.
    pub fn parse_declared(
        value: &Value,
        index: usize,
        arg_names: &[(String, String)],
        declares_result: &dyn Fn(usize) -> bool,
    ) -> Result<Self, String> {
        let map = value.as_object().ok_or_else(|| {
            "\"set\" is an object with the row-relative \"path\" and the \"value\"".to_owned()
        })?;
        let unknown = map
            .keys()
            .find(|key| !matches!(key.as_str(), "path" | "value"));
        if let Some(key) = unknown {
            return Err(format!(
                "a set takes no keys but \"path\" and \"value\"; it names {key:?}"
            ));
        }
        let path = match map.get("path").and_then(Value::as_str) {
            Some(path) => path.to_owned(),
            None => {
                return Err(format!(
                    "the set of step {index} names the row-relative field it writes \
                     (\"grade\", or the pointer form \"/grade\")"
                ))
            }
        };
        let value = match map.get("value") {
            Some(value) => RecipeValue::from_declaration(value, index, arg_names, declares_result)?,
            None => {
                return Err(format!(
                    "the set of step {index} carries the value it writes"
                ))
            }
        };
        Ok(RecipeSet { path, value })
    }

    /// The set mapping as the declaration spells it.
    pub fn to_json(&self) -> Value {
        json!({
            "path": self.path,
            "value": self.value.to_json(),
        })
    }
}

// ------------------------------------------------------------ the steps

/// The step op a declaration spells, in the names the dialect carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecipeStepOp {
    /// A whole-field set on one object.
    Set,
    /// A set over each row the selector matches.
    SetWhere,
    /// One child row appended into a collection.
    InsertRows,
    /// Every child row the selector matches, removed.
    RemoveRows,
    /// A new object of a kind.
    Create,
    /// An object removed; never cascades.
    Delete,
}

impl RecipeStepOp {
    /// The op names, in the list's own order.
    pub const ALL: [RecipeStepOp; 6] = [
        RecipeStepOp::Set,
        RecipeStepOp::SetWhere,
        RecipeStepOp::InsertRows,
        RecipeStepOp::RemoveRows,
        RecipeStepOp::Create,
        RecipeStepOp::Delete,
    ];

    /// The op's name as the declaration spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            RecipeStepOp::Set => "Set",
            RecipeStepOp::SetWhere => "SetWhere",
            RecipeStepOp::InsertRows => "InsertRows",
            RecipeStepOp::RemoveRows => "RemoveRows",
            RecipeStepOp::Create => "Create",
            RecipeStepOp::Delete => "Delete",
        }
    }

    /// Reads the op name one declaration's step carries.
    pub fn from_declaration(text: &str) -> Option<Self> {
        RecipeStepOp::ALL
            .iter()
            .copied()
            .find(|op| op.as_str() == text)
    }
}

/// One step of a recipe. Every mutating step names its target and its
/// expected revision (`Create` creates its own target).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecipeStep {
    /// A whole-field set on one object, the write form the change op serves.
    Set {
        kind: String,
        target: RecipeAddress,
        expected_rev: RecipeExpectedRev,
        /// The field the set writes, a JSON pointer into the record.
        path: String,
        value: RecipeValue,
    },
    /// The set's field written on each row the selector matches, resolved
    /// once against the object's pre-recipe revision before anything writes.
    SetWhere {
        kind: String,
        target: RecipeAddress,
        expected_rev: RecipeExpectedRev,
        select: RecipeWhere,
        set: RecipeSet,
        row_cap: Option<u64>,
    },
    /// One child row appended into a collection of the target object; the
    /// collection's path and the row's value.
    InsertRows {
        kind: String,
        target: RecipeAddress,
        expected_rev: RecipeExpectedRev,
        path: String,
        value: RecipeValue,
        row_cap: Option<u64>,
    },
    /// Every child row the selector matches, removed from the collection.
    RemoveRows {
        kind: String,
        target: RecipeAddress,
        expected_rev: RecipeExpectedRev,
        path: String,
        select: RecipeWhere,
        row_cap: Option<u64>,
    },
    /// A new object of a kind; its declared result (the reference, the kind
    /// and the revision its summary answers) later steps address. The create
    /// op takes no parent binding in this version, so the step carries none.
    Create { kind: String, params: RecipeValue },
    /// An object removed, by its reference. A recipe's delete does not
    /// cascade: the declaration's `cascade` key is false or absent.
    Delete {
        target: RecipeAddress,
        expected_rev: RecipeExpectedRev,
    },
}

impl RecipeStep {
    /// The op the step carries.
    pub fn op(&self) -> RecipeStepOp {
        match self {
            RecipeStep::Set { .. } => RecipeStepOp::Set,
            RecipeStep::SetWhere { .. } => RecipeStepOp::SetWhere,
            RecipeStep::InsertRows { .. } => RecipeStepOp::InsertRows,
            RecipeStep::RemoveRows { .. } => RecipeStepOp::RemoveRows,
            RecipeStep::Create { .. } => RecipeStepOp::Create,
            RecipeStep::Delete { .. } => RecipeStepOp::Delete,
        }
    }

    /// The kind the step addresses; a `Delete` resolves its target's kind at
    /// run time and carries none.
    pub fn target_kind(&self) -> Option<&str> {
        match self {
            RecipeStep::Set { kind, .. }
            | RecipeStep::SetWhere { kind, .. }
            | RecipeStep::InsertRows { kind, .. }
            | RecipeStep::RemoveRows { kind, .. }
            | RecipeStep::Create { kind, .. } => Some(kind),
            RecipeStep::Delete { .. } => None,
        }
    }

    /// The target the step addresses; a `Create` creates its own.
    pub fn target(&self) -> Option<&RecipeAddress> {
        match self {
            RecipeStep::Set { target, .. }
            | RecipeStep::SetWhere { target, .. }
            | RecipeStep::InsertRows { target, .. }
            | RecipeStep::RemoveRows { target, .. }
            | RecipeStep::Delete { target, .. } => Some(target),
            RecipeStep::Create { .. } => None,
        }
    }

    /// The revision the step expects; a `Create` declares none.
    pub fn expected_rev(&self) -> Option<RecipeExpectedRev> {
        match self {
            RecipeStep::Set { expected_rev, .. }
            | RecipeStep::SetWhere { expected_rev, .. }
            | RecipeStep::InsertRows { expected_rev, .. }
            | RecipeStep::RemoveRows { expected_rev, .. }
            | RecipeStep::Delete { expected_rev, .. } => Some(expected_rev.clone()),
            RecipeStep::Create { .. } => None,
        }
    }

    /// The rows one row-form step walks: the where's own field path (the
    /// delete's and the insert's step path). The recipes' where carries the
    /// full form (the collection and the row pointer); the insert's step
    /// names its own collection. `None` answers a step that walks no rows.
    pub fn select_path(&self) -> Option<&str> {
        match self {
            RecipeStep::SetWhere { select, .. } | RecipeStep::RemoveRows { select, .. } => {
                Some(select.path.as_str())
            }
            RecipeStep::InsertRows { path, .. } => Some(path.as_str()),
            _ => None,
        }
    }

    /// The where the step's rows compare through; `None` answers a step that
    /// walks no rows.
    pub fn select(&self) -> Option<&RecipeWhere> {
        match self {
            RecipeStep::SetWhere { select, .. } | RecipeStep::RemoveRows { select, .. } => {
                Some(select)
            }
            _ => None,
        }
    }

    /// The affected-row cap the step declares; `None` carries the dialect's
    /// default.
    pub fn row_cap(&self) -> Option<u64> {
        match self {
            RecipeStep::SetWhere { row_cap, .. }
            | RecipeStep::InsertRows { row_cap, .. }
            | RecipeStep::RemoveRows { row_cap, .. } => *row_cap,
            _ => None,
        }
    }

    /// The step as the declaration spells it.
    pub fn to_json(&self) -> Value {
        let op = self.op();
        let mut map = Map::new();
        map.insert("op".to_owned(), json!(op.as_str()));
        let mut write = |key: &str, value| {
            map.insert(key.to_owned(), value);
        };
        match self {
            RecipeStep::Set {
                kind,
                target,
                expected_rev,
                path,
                value,
            } => {
                write("kind", json!(kind));
                write("ref", target.to_json());
                write("expected_rev", expected_rev.clone().to_json());
                write("path", json!(path));
                write("value", value.to_json());
            }
            RecipeStep::SetWhere {
                kind,
                target,
                expected_rev,
                select,
                set,
                row_cap,
            } => {
                write("kind", json!(kind));
                write("ref", target.to_json());
                write("expected_rev", expected_rev.clone().to_json());
                write("where", select.to_json());
                write("set", RecipeSet::to_json(set));
                if let Some(cap) = row_cap {
                    write("row_cap", json!(cap));
                }
            }
            RecipeStep::InsertRows {
                kind,
                target,
                expected_rev,
                path,
                value,
                row_cap,
            } => {
                write("kind", json!(kind));
                write("ref", target.to_json());
                write("expected_rev", expected_rev.clone().to_json());
                write("path", json!(path));
                write("value", value.to_json());
                if let Some(cap) = row_cap {
                    write("row_cap", json!(cap));
                }
            }
            RecipeStep::RemoveRows {
                kind,
                target,
                expected_rev,
                path,
                select,
                row_cap,
            } => {
                write("kind", json!(kind));
                write("ref", target.to_json());
                write("expected_rev", expected_rev.clone().to_json());
                write("path", json!(path));
                write("where", select.to_json());
                if let Some(cap) = row_cap {
                    write("row_cap", json!(cap));
                }
            }
            RecipeStep::Create { kind, params } => {
                write("kind", json!(kind));
                write("params", params.to_json());
            }
            RecipeStep::Delete {
                target,
                expected_rev,
            } => {
                write("ref", target.to_json());
                write("expected_rev", expected_rev.clone().to_json());
            }
        }
        Value::Object(map)
    }
}

// --------------------------------------------------------------- the recipe

/// The recipe one `Recipe`-kind command carries: the steps the host runs in
/// declaration order, immutable after.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Recipe {
    steps: Vec<RecipeStep>,
}

impl Recipe {
    /// The recipe a declaration builds step by step.
    pub fn new() -> Self {
        Recipe::default()
    }

    /// Adds a step. `Err` answers the 256-step cap, so a builder past the
    /// cap refuses instead of pressing on.
    pub fn step(mut self, step: RecipeStep) -> Result<Self, String> {
        if self.steps.len() >= MAX_RECIPE_STEPS {
            return Err(format!(
                "the recipe carries more than {MAX_RECIPE_STEPS} steps; a recipe is a plan \
                 the host must still read whole"
            ));
        }
        self.steps.push(step);
        Ok(self)
    }

    /// The steps the recipe carries, in declaration order.
    pub fn steps(&self) -> &[RecipeStep] {
        &self.steps
    }

    /// The count the recipe carries.
    pub fn len(&self) -> usize {
        self.steps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// The recipe as the declarations' `recipe` key carries it.
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("dialect".to_owned(), json!(RECIPE_DIALECT));
        map.insert(
            "steps".to_owned(),
            Value::Array(self.steps.iter().map(|step| step.to_json()).collect()),
        );
        Value::Object(map)
    }

    /// The recipe's declaration JSON parsed and validated. The source carries
    /// `dialect` at `recipe@1` and the steps the dialect declares, in the
    /// shapes above; the caps are checked here before anything reads further:
    /// the 256 steps, a step's row cap at or under 10,000, and the source's
    /// own 64 KiB. `args_schema` is the command's argument schema, whose
    /// declared property names every `$args.NAME` must carry; `None` stands
    /// for a schema that declares no arguments, so a recipe may not reference
    /// one.
    pub fn parse(source: &Value, args_schema: Option<&Value>) -> Result<Self, String> {
        let source_bytes = serde_json::to_vec(source)
            .map_err(|error| format!("the recipe does not serialize: {error}"))?;
        if source_bytes.len() > MAX_RECIPE_SOURCE_BYTES {
            return Err(format!(
                "the recipe's source is {} bytes, more than the \
                 {MAX_RECIPE_SOURCE_BYTES} bytes one recipe may carry",
                source_bytes.len()
            ));
        }
        let map = source
            .as_object()
            .ok_or_else(|| "a recipe is an object with \"dialect\" and \"steps\"".to_owned())?;
        let unknown = map
            .keys()
            .find(|key| !matches!(key.as_str(), "dialect" | "steps"));
        if let Some(key) = unknown {
            return Err(format!(
                "a recipe takes no keys but \"dialect\" and \"steps\"; it names {key:?}"
            ));
        }
        match map.get("dialect").and_then(Value::as_str) {
            Some(dialect) if dialect == RECIPE_DIALECT => {}
            Some(other) => {
                return Err(format!(
                    "the recipe's dialect carries {other:?}, not {RECIPE_DIALECT:?}"
                ))
            }
            None => return Err(format!("a recipe names its dialect, {RECIPE_DIALECT:?}")),
        }
        let steps = map.get("steps").and_then(Value::as_array).ok_or_else(|| {
            "a recipe carries the steps it runs as a list of step objects".to_owned()
        })?;
        if steps.is_empty() {
            return Err(
                "a recipe carries at least one step; the empty recipe runs nothing".to_owned(),
            );
        }
        if steps.len() > MAX_RECIPE_STEPS {
            return Err(format!(
                "the recipe carries {} steps, more than the {MAX_RECIPE_STEPS} one recipe \
                 may carry",
                steps.len()
            ));
        }
        let arg_names = Recipe::declared_arg_names(args_schema);
        let mut parsed: Vec<RecipeStep> = Vec::with_capacity(steps.len());
        for (index, entry) in steps.iter().enumerate() {
            let step = parse_step(entry, index, &arg_names, &parsed);
            parsed.push(step?);
        }
        Ok(Recipe { steps: parsed })
    }

    /// The argument names the command's input schema's top-level
    /// `properties` declare, as the schema spells them beside the uppercase
    /// form the comparisons match with.
    fn declared_arg_names(schema: Option<&Value>) -> Vec<(String, String)> {
        schema
            .and_then(Value::as_object)
            .and_then(|schema| schema.get("properties"))
            .and_then(Value::as_object)
            .map(|properties| {
                properties
                    .keys()
                    .map(|name| (name.to_owned(), name.to_uppercase()))
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// Whether step `number` of the recipe's earlier steps declares a result:
/// only a `Create` step does.
fn earlier_declares_result(earlier: &[RecipeStep], number: usize) -> bool {
    earlier
        .get(number)
        .is_some_and(|step| step.op() == RecipeStepOp::Create)
}

/// What the host's field catalog answers for one path of one kind (S04):
/// the recipe's registration and the executor's row walks read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecipeFieldFact {
    /// The catalog lists the path as one of the kind's fields or as a
    /// child-row collection the kind carries.
    pub known: bool,
    /// A write against the field is served (the catalog's writable flag).
    pub writable: bool,
    /// The field is a child-row collection.
    pub sequence: bool,
    /// The host assigns the field's value: a write target is refused with
    /// `HostAssignedField` (B5).
    pub host_assigned: bool,
    /// The listed collection the path walks rows of, when it carries one: a
    /// where path ``"/gradient_points/station"`` names its collection
    /// (`"/gradient_points"`) beside the pointer rows are matched at; a
    /// collection's own name names itself with the empty pointer. `None`
    /// says the catalog serves no row source for this path.
    pub row_source: Option<String>,
}

impl RecipeFieldFact {
    /// The fact the catalog answers for a path it does not list.
    pub const UNLISTED: Self = Self {
        known: false,
        writable: false,
        sequence: false,
        host_assigned: false,
        row_source: None,
    };
}

/// The API major the recipe dialect arrives with (plan 6.6: the manifest
/// additions are gated on the new major). A recipe command from a plugin
/// that declares less is refused at registration with this number.
pub const RECIPE_API_MAJOR: u32 = 54;

/// Reads one step of the declaration, with the steps parsed ahead of it in
/// hand: a `$steps.N` reference names an earlier `Create`'s result.
fn parse_step(
    entry: &Value,
    index: usize,
    arg_names: &[(String, String)],
    earlier: &[RecipeStep],
) -> Result<RecipeStep, String> {
    let map = entry
        .as_object()
        .ok_or_else(|| format!("step {index} is an object with \"op\" and its own keys"))?;
    let op_text = map
        .get("op")
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| format!("step {index} names its op"))?;
    let op = RecipeStepOp::from_declaration(op_text).ok_or_else(|| {
        format!(
            "step {index} names the op {op_text:?}, which the dialect does not declare; the \
             steps are Set, SetWhere, InsertRows, RemoveRows, Create, Delete"
        )
    })?;
    let declares_result = |number: usize| earlier_declares_result(earlier, number);
    let missing = |keys: &[&str]| -> Result<(), String> {
        keys.iter()
            .find(|key| map.get(**key).is_none())
            .map_or(Ok(()), |key| {
                Err(format!("step {index} of a {op:?} plan carries no {key:?}"))
            })
    };
    let unknown_key = |keys: &[&str]| -> Result<(), String> {
        map.keys()
            .find(|key| *key != "op" && !keys.contains(&key.as_str()))
            .map_or(Ok(()), |key| {
                Err(format!(
                    "the {op:?} step {index} names the key {key:?}, which the dialect does \
                     not read; its keys are {keys:?} beside \"op\""
                ))
            })
    };
    let kind_of = || -> Result<String, String> {
        map.get("kind")
            .and_then(Value::as_str)
            .filter(|kind| !kind.trim().is_empty())
            .map(str::to_owned)
            .ok_or_else(|| format!("step {index} of a {op:?} plan names a usable kind"))
    };
    let address_of = || -> Result<RecipeAddress, String> {
        map.get("ref")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map_or_else(
                || Err(format!("step {index} of a {op:?} plan names \"ref\"")),
                |address| declared_address(address, index, arg_names, &declares_result, op),
            )
    };
    let expected_rev_of = || -> Result<RecipeExpectedRev, String> {
        let text = map
            .get("expected_rev")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty());
        if let Some(text) = text {
            return declared_expected_rev(text, index, arg_names, &declares_result);
        }
        match map.get("expected_rev").and_then(Value::as_u64) {
            Some(rev) => Ok(RecipeExpectedRev::Literal(rev)),
            None => Err(format!(
                "step {index}'s \"expected_rev\" is an argument reference ($args.NAME), a \
                 step result ($steps.N.rev) or a revision number"
            )),
        }
    };
    let path_of = || -> Result<String, String> {
        let path = map
            .get("path")
            .and_then(Value::as_str)
            .filter(|path| !path.is_empty());
        match path {
            Some(path) if path.starts_with('/') => Ok(path.to_owned()),
            Some(other) => Err(format!(
                "the path step {index} names is JSON pointer text into the record \
                 (\"/civil/name\"), not {other:?}"
            )),
            None => Err(format!(
                "step {index} of a {op:?} plan names the record path it addresses"
            )),
        }
    };
    let row_cap_of = || -> Result<Option<u64>, String> {
        match map.get("row_cap") {
            None | Some(Value::Null) => Ok(None),
            Some(cap) => match cap.as_u64() {
                Some(cap) if cap <= DEFAULT_RECIPE_ROW_CAP => Ok(Some(cap)),
                Some(cap) => Err(format!(
                    "the row cap of step {index} is {cap}, more than the \
                     {DEFAULT_RECIPE_ROW_CAP} rows one step affects; a declared cap lowers \
                     the default and never raises it"
                )),
                None => Err(format!(
                    "step {index}'s \"row_cap\" is the count of rows the step affects"
                )),
            },
        }
    };
    let static_value_of = || -> Result<RecipeValue, String> {
        let value = map
            .get("value")
            .ok_or_else(|| format!("step {index} of a {op:?} plan carries the value it writes"))?;
        RecipeValue::from_declaration(value, index, arg_names, &declares_result)
    };
    let where_of = |key: &str| -> Result<RecipeWhere, String> {
        let value = map.get(key).ok_or_else(|| {
            format!("step {index} of a {op:?} plan carries a \"where\" and its comparisons")
        })?;
        RecipeWhere::parse_declared(value, index, arg_names, &declares_result)
    };
    match op {
        RecipeStepOp::Set => {
            const KEYS: [&str; 5] = ["kind", "ref", "expected_rev", "path", "value"];
            unknown_key(&KEYS)?;
            missing(&KEYS)?;
            Ok(RecipeStep::Set {
                kind: kind_of()?,
                target: address_of()?,
                expected_rev: expected_rev_of()?,
                path: path_of()?,
                value: static_value_of()?,
            })
        }
        RecipeStepOp::SetWhere => {
            const KEYS: [&str; 6] = ["kind", "ref", "expected_rev", "where", "set", "row_cap"];
            const REQUIRED: [&str; 5] = ["kind", "ref", "expected_rev", "where", "set"];
            unknown_key(&KEYS)?;
            missing(&REQUIRED)?;
            Ok(RecipeStep::SetWhere {
                kind: kind_of()?,
                target: address_of()?,
                expected_rev: expected_rev_of()?,
                select: where_of("where")?,
                set: declared_set(
                    map.get("set"),
                    index,
                    arg_names,
                    &declares_result,
                    "\"set\" is an object with the row-relative \"path\" and the \"value\"",
                )?,
                row_cap: row_cap_of()?,
            })
        }
        RecipeStepOp::InsertRows => {
            const KEYS: [&str; 6] = ["kind", "ref", "expected_rev", "path", "value", "row_cap"];
            const REQUIRED: [&str; 5] = ["kind", "ref", "expected_rev", "path", "value"];
            unknown_key(&KEYS)?;
            missing(&REQUIRED)?;
            Ok(RecipeStep::InsertRows {
                kind: kind_of()?,
                target: address_of()?,
                expected_rev: expected_rev_of()?,
                path: path_of()?,
                value: static_value_of()?,
                row_cap: row_cap_of()?,
            })
        }
        RecipeStepOp::RemoveRows => {
            const KEYS: [&str; 6] = ["kind", "ref", "expected_rev", "path", "where", "row_cap"];
            const REQUIRED: [&str; 5] = ["kind", "ref", "expected_rev", "path", "where"];
            unknown_key(&KEYS)?;
            missing(&REQUIRED)?;
            Ok(RecipeStep::RemoveRows {
                kind: kind_of()?,
                target: address_of()?,
                expected_rev: expected_rev_of()?,
                path: path_of()?,
                select: where_of("where")?,
                row_cap: row_cap_of()?,
            })
        }
        RecipeStepOp::Create => {
            const KEYS: [&str; 2] = ["kind", "params"];
            unknown_key(&KEYS)?;
            missing(&KEYS)?;
            let kind = kind_of()?;
            let params = map
                .get("params")
                .filter(|value| value.is_object())
                .ok_or_else(|| {
                    format!(
                        "the Create step {index} names the kind {kind:?} and carries the \
                         \"params\" the create op's arguments carry"
                    )
                })?;
            let params = RecipeValue::from_declaration(params, index, arg_names, &declares_result)?;
            Ok(RecipeStep::Create { kind, params })
        }
        RecipeStepOp::Delete => {
            const KEYS: [&str; 3] = ["ref", "expected_rev", "cascade"];
            unknown_key(&KEYS)?;
            missing(&KEYS[..2])?;
            match map.get("cascade") {
                None | Some(Value::Null) | Some(Value::Bool(false)) => {}
                Some(Value::Bool(true)) => {
                    return Err(format!(
                        "the Delete step {index} carries \"cascade\": true, and a recipe's \
                         delete does not cascade; cascading deletes stay behind the \
                         confirmation token only a direct request carries"
                    ))
                }
                Some(other) => {
                    return Err(format!(
                        "step {index}'s \"cascade\" is false or absent, not {other:?}"
                    ))
                }
            }
            Ok(RecipeStep::Delete {
                target: address_of()?,
                expected_rev: expected_rev_of()?,
            })
        }
    }
}

/// The set mapping under `value`, or `Err` when the step carries no set.
fn declared_set(
    value: Option<&Value>,
    index: usize,
    arg_names: &[(String, String)],
    declares_result: &dyn Fn(usize) -> bool,
    absent_reason: &str,
) -> Result<RecipeSet, String> {
    match value {
        Some(value) => RecipeSet::parse_declared(value, index, arg_names, declares_result),
        None => Err(absent_reason.to_owned()),
    }
}

/// The object address a step's declaration spells.
fn declared_address(
    address: &str,
    index: usize,
    arg_names: &[(String, String)],
    declares_result: &dyn Fn(usize) -> bool,
    op: RecipeStepOp,
) -> Result<RecipeAddress, String> {
    if let Some(name) = address.strip_prefix("$args.") {
        if name.is_empty() {
            return Err(format!("step {index}'s \"ref\" names no argument"));
        }
        RecipeValue::check_arg_name(name, arg_names)?;
        return Ok(RecipeAddress::Arg(name.to_owned()));
    }
    if let Some(tail) = address.strip_prefix("$steps.") {
        let number: usize = tail
            .strip_suffix(".ref")
            .and_then(|head| head.parse().ok())
            .ok_or_else(|| {
                format!(
                    "step {index}'s \"ref\" is an argument reference ($args.NAME) or a step \
                     result ($steps.N.ref), not {address:?}"
                )
            })?;
        if number >= index {
            return Err(format!(
                "step {index}'s \"ref\" names $steps.{number}, which is not an earlier step \
                 of this recipe"
            ));
        }
        if !declares_result(number) {
            return Err(format!(
                "the {op:?} step {index}'s \"ref\" names $steps.{number}, which declares no \
                 own result; the object it addresses rides the declared result of a Create step"
            ));
        }
        // A created object is addressable only by direct paths, not by a new
        // selector, so the row forms' target stays an argument's.
        if matches!(
            op,
            RecipeStepOp::SetWhere | RecipeStepOp::InsertRows | RecipeStepOp::RemoveRows
        ) {
            return Err(format!(
                "the {op:?} step {index}'s \"ref\" names $steps.{number}: a created object \
                 is addressable only by direct paths, and these rows' selector resolves no \
                 rows of one"
            ));
        }
        return Ok(RecipeAddress::Step(number));
    }
    Err(format!(
        "step {index}'s \"ref\" addresses an object of its own — a literal; a recipe \
         addresses only objects passed in as arguments ($args.NAME) or produced by an \
         earlier step ($steps.N.ref)"
    ))
}

/// The `expected_rev` a step's declaration spells.
fn declared_expected_rev(
    text: &str,
    index: usize,
    arg_names: &[(String, String)],
    declares_result: &dyn Fn(usize) -> bool,
) -> Result<RecipeExpectedRev, String> {
    if let Some(name) = text.strip_prefix("$args.") {
        if name.is_empty() {
            return Err(format!("step {index}'s \"expected_rev\" names no argument"));
        }
        RecipeValue::check_arg_name(name, arg_names)?;
        return Ok(RecipeExpectedRev::Arg(name.to_owned()));
    }
    if let Some(tail) = text.strip_prefix("$steps.") {
        let number: usize = tail
            .strip_suffix(".rev")
            .and_then(|head| head.parse().ok())
            .ok_or_else(|| {
                format!(
                    "step {index}'s \"expected_rev\" is an argument reference, a step result \
                     ($steps.N.rev) or a revision number, not {text:?}"
                )
            })?;
        if number >= index {
            return Err(format!(
                "step {index}'s \"expected_rev\" names $steps.{number}, which is not an \
                 earlier step of this recipe"
            ));
        }
        if !declares_result(number) {
            return Err(format!(
                "step {index}'s \"expected_rev\" names $steps.{number}, which declares no \
                 own result; the revision rides the declared result of a Create step"
            ));
        }
        return Ok(RecipeExpectedRev::Step(number));
    }
    Err(format!(
        "step {index}'s \"expected_rev\" is an argument reference ($args.NAME), a step \
         result ($steps.N.rev) or a revision number, not {text:?}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The schema the tests' command declares.
    fn args_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "alignment": { "type": "string" },
                "alignment_rev": { "type": "integer" },
                "point": { "type": "string" },
                "point_rev": { "type": "integer" },
                "from": { "type": "number" },
                "to": { "type": "number" },
                "grade": { "type": "number" },
            },
        })
    }

    fn set_step(ref_text: &str, rev: Value) -> Value {
        json!({
            "op": "Set", "kind": "cogo_point", "ref": ref_text,
            "expected_rev": rev, "path": "/civil/description", "value": "revised",
        })
    }

    fn recipe_of(steps: Value) -> Value {
        json!({ "dialect": "recipe@1", "steps": steps })
    }

    /// The plan's example recipe, as the declarations carry it, builds the
    /// same steps back: a build and a read of one recipe equal each other.
    #[test]
    fn the_builder_round_trips_its_declaration() {
        let source = json!({
            "dialect": "recipe@1",
            "steps": [
                { "op": "SetWhere", "kind": "alignment", "ref": "$args.alignment",
                  "expected_rev": "$args.alignment_rev",
                  "where": { "path": "/gradient_points/station",
                             "gte": "$args.from", "lte": "$args.to" },
                  "set": { "path": "grade", "value": "$args.grade" },
                  "row_cap": 10000 },
                { "op": "InsertRows", "kind": "alignment", "ref": "$args.alignment",
                  "expected_rev": "$args.alignment_rev", "path": "/speed_zones",
                  "value": { "from": "$args.from", "to": "$args.to" } },
                set_step("$args.point", json!("$args.point_rev")),
                { "op": "Create", "kind": "cogo_point",
                  "params": { "position": [1.0, 2.0, 3.0] } },
                { "op": "Delete", "ref": "$steps.3.ref",
                  "expected_rev": "$steps.3.rev" } ],
        });
        let parsed = Recipe::parse(&source, Some(&args_schema())).expect("the example parses");
        let steps = parsed.steps();
        assert_eq!(steps.len(), 5);
        assert_eq!(steps[0].op(), RecipeStepOp::SetWhere);
        assert_eq!(steps[1].op(), RecipeStepOp::InsertRows);
        assert_eq!(steps[2].op(), RecipeStepOp::Set);
        assert_eq!(steps[3].op(), RecipeStepOp::Create);
        assert_eq!(steps[4].op(), RecipeStepOp::Delete);
        match &steps[0] {
            RecipeStep::SetWhere {
                select,
                set,
                row_cap,
                ..
            } => {
                assert_eq!(select.path, "/gradient_points/station");
                assert_eq!(*row_cap, Some(10_000));
                assert_eq!(set.path, "grade");
                assert_eq!(set.value, RecipeValue::arg("grade"));
                match &select.gte {
                    Some(RecipeValue::Arg(name)) => assert_eq!(name, "from"),
                    other => panic!("the where's gte is $args.from, not {other:?}"),
                }
            }
            _ => panic!("step 0 is a SetWhere"),
        }
        assert_eq!(parsed.to_json(), source, "the same declaration builds back");
        // The row value walked its nested argument references.
        let RecipeStep::InsertRows { value, .. } = &steps[1] else {
            panic!("step 1 is an InsertRows");
        };
        assert_eq!(
            value.to_json(),
            json!({ "from": "$args.from", "to": "$args.to" })
        );
        // A default row cap: the second step names none.
        assert_eq!(steps[1].row_cap(), None);
    }

    /// The dialect's own tags: the ops' own names and the Recipe kind's,
    /// as the plan pins them. The kinds' own list is a third one, and the
    /// names the declarations spell carry it back.
    #[test]
    fn the_dialect_names_are_pinned() {
        assert_eq!(
            RecipeStepOp::ALL
                .iter()
                .map(|op| op.as_str())
                .collect::<Vec<_>>(),
            [
                "Set",
                "SetWhere",
                "InsertRows",
                "RemoveRows",
                "Create",
                "Delete"
            ]
        );
        assert_eq!(RECIPE_DIALECT, "recipe@1");
    }

    /// The shapes the dialect refuses, with one reason each; the plan's
    /// registration refusal names the same cases its own list carries.
    #[test]
    fn the_parser_refuses_shapes_outside_the_dialect() {
        let schema = args_schema();
        let refuses = |reason: &str, steps: Value| {
            let source = recipe_of(steps);
            let message = Recipe::parse(&source, Some(&schema))
                .err()
                .unwrap_or_else(|| panic!("the parse was expected to refuse: {reason}"));
            assert!(
                message.contains(reason),
                "the refusal expected to name {reason:?}, was {message:?}"
            );
        };
        let whole_refuses = |reason: &str, source: Value| {
            let message = Recipe::parse(&source, Some(&schema))
                .err()
                .unwrap_or_else(|| panic!("the parse was expected to refuse: {reason}"));
            assert!(
                message.contains(reason),
                "the refusal expected to name {reason:?}, was {message:?}"
            );
        };
        // The dialect and the steps' list.
        whole_refuses("an object with", json!("a whole source"));
        whole_refuses(
            "not \"recipe@1\"",
            json!({ "dialect": "recipe@2", "steps": [set_step("$args.point", json!(1))] }),
        );
        // The tag pins exactly: the other tag comparisons of the plan read
        // exact text, and a case that differs is another spelling.
        whole_refuses(
            "not \"recipe@1\"",
            json!({ "dialect": "RECIPE@1", "steps": [set_step("$args.point", json!(1))] }),
        );
        whole_refuses(
            "\"Recipe@1\"",
            json!({ "dialect": "Recipe@1", "steps": [set_step("$args.point", json!(1))] }),
        );
        whole_refuses(
            "names its dialect",
            json!({ "steps": [set_step("$args.point", json!(1))] }),
        );
        whole_refuses(
            "runs nothing",
            json!({ "dialect": "recipe@1", "steps": [] }),
        );
        whole_refuses(
            "a list of step objects",
            json!({ "dialect": "recipe@1", "steps": "nowhere" }),
        );
        // The shapes a step's own keys take.
        refuses(
            "the dialect does not read",
            json!([{ "op": "InsertRows", "kind": "cogo_point", "ref": "$args.point",
                    "expected_rev": 1, "path": "/civil/name", "value": {}, "extra": 1 }]),
        );
        refuses(
            "which the dialect does not declare",
            json!([{ "op": "Rename", "kind": "cogo_point", "ref": "$args.point",
                    "expected_rev": 1, "path": "/civil/name", "value": "revised" }]),
        );
        refuses(
            "carries no \"value\"",
            json!([{ "op": "Set", "kind": "cogo_point", "ref": "$args.point",
                    "expected_rev": 1, "path": "/civil/name" }]),
        );
        refuses(
            "carries no \"path\"",
            json!([{ "op": "Set", "kind": "cogo_point", "ref": "$args.point",
                    "expected_rev": 1, "value": "revised" }]),
        );
        refuses(
            "is JSON pointer text into the record",
            json!([{ "op": "Set", "kind": "cogo_point", "ref": "$args.point",
                    "expected_rev": 1, "path": "civil_name", "value": "revised" }]),
        );
        refuses(
            "carries no \"kind\"",
            json!([{ "op": "Set", "ref": "$args.point", "expected_rev": 1,
                    "path": "/civil/name", "value": "revised" }]),
        );
        // The addresses.
        refuses(
            "addresses an object of its own",
            json!([{ "op": "Set", "kind": "cogo_point", "ref": "DEADBEEF",
                    "expected_rev": 1, "path": "/civil/name", "value": "revised" }]),
        );
        refuses(
            "or a step result ($steps.N.ref)",
            json!([set_step("$args.point", json!(1)),
                   { "op": "Delete", "ref": "$steps.2.rev", "expected_rev": 1 }]),
        );
        refuses(
            "is not an earlier step",
            json!([set_step("$args.point", json!(1)),
                   { "op": "Delete", "ref": "$steps.2.ref", "expected_rev": 1 }]),
        );
        refuses(
            "declares no own result",
            json!([set_step("$args.point", json!(1)),
                   { "op": "Set", "kind": "cogo_point", "ref": "$steps.0.ref",
                     "expected_rev": 1, "path": "/civil/description", "value": "revised" }]),
        );
        // The expected revisions.
        refuses(
            "expected_rev",
            json!([{ "op": "Set", "kind": "cogo_point", "ref": "$args.point",
                    "path": "/civil/name", "value": "revised" }]),
        );
        refuses(
            "or a revision number",
            json!([{ "op": "Set", "kind": "cogo_point", "ref": "$args.point",
                    "expected_rev": "0x2A", "path": "/civil/name", "value": "revised" }]),
        );
        refuses(
            "or a revision number",
            json!([{ "op": "Create", "kind": "cogo_point", "params": {} },
                   { "op": "Set", "kind": "cogo_point", "ref": "$steps.0.ref",
                     "expected_rev": "$steps.0.ref", "path": "/civil/name",
                     "value": "revised" }]),
        );
        // The row caps.
        refuses(
            "never raises it",
            json!([{ "op": "SetWhere", "kind": "cogo_point", "ref": "$args.point",
                    "expected_rev": 1, "where": { "path": "", "eq": 1 },
                    "set": { "path": "grade", "value": 1 }, "row_cap": 10001 }]),
        );
        // The delete's cascade.
        refuses(
            "does not cascade",
            json!([{ "op": "Delete", "ref": "$args.point", "expected_rev": 1,
                    "cascade": true }]),
        );
        // The arguments' names.
        refuses(
            "the command's input schema declares",
            json!([{ "op": "Set", "kind": "cogo_point", "ref": "$args.nope",
                    "expected_rev": 1, "path": "/civil/name", "value": "revised" }]),
        );
        // The create's params must be an object the create op carries.
        refuses(
            "\"params\" the create op's arguments carry",
            json!([{ "op": "Create", "kind": "cogo_point", "params": 7 }]),
        );
    }

    /// The 256-step cap and the source's 64 KiB cap; a recipe at the caps
    /// parses whole and the next one refuses.
    #[test]
    fn the_caps_refuse_the_recipe_over_them() {
        let schema = args_schema();
        let step_json = json!({ "op": "Set", "kind": "cogo_point", "ref": "x" });
        let one_step = |n: usize| {
            json!({
                "op": "Set", "kind": "cogo_point", "ref": "$args.point",
                "expected_rev": 1, "path": "/civil/description", "value": n,
            })
        };
        let _ = step_json;
        let at_cap: Vec<Value> = (0..MAX_RECIPE_STEPS).map(one_step).collect();
        let source = recipe_of(Value::Array(at_cap.clone()));
        let parsed = Recipe::parse(&source, Some(&schema)).expect("the recipe at the cap parses");
        assert_eq!(parsed.len(), MAX_RECIPE_STEPS);
        let one = || one_step(0);
        let over_cap = Value::Array({
            let mut steps = std::vec::Vec::with_capacity(MAX_RECIPE_STEPS + 1);
            steps.extend(at_cap);
            steps.push(one());
            steps
        });
        let message = Recipe::parse(&recipe_of(over_cap), Some(&schema))
            .expect_err("the recipe over the cap refuses");
        assert!(
            message.contains("256 one recipe may carry"),
            "the refusal names the step cap, was {message:?}"
        );
        // The source's own cap: one value's literal past 64 KiB.
        let big = json!({
            "op": "Set", "kind": "cogo_point", "ref": "$args.point",
            "expected_rev": 1, "path": "/civil/description",
            "value": "x".repeat(MAX_RECIPE_SOURCE_BYTES),
        });
        let message = Recipe::parse(&recipe_of(json!([big])), Some(&schema))
            .expect_err("the recipe over the source's byte cap refuses");
        assert!(
            message.contains("bytes one recipe may carry"),
            "the refusal names the source cap, was {message:?}"
        );
    }
}
