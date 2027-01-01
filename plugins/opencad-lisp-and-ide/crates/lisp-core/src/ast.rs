use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::{Rc, Weak};
use std::sync::{Arc, OnceLock, RwLock};

use crate::env::Env;
use crate::error::LispError;

/// Pre-interned symbol names indexed `0..PREINTERNED_SYMBOLS.len()`.
const PREINTERNED_SYMBOLS: &[&str] = &[
    "",
    "QUOTE",
    "FUNCTION",
    "QUASIQUOTE",
    "UNQUOTE",
    "UNQUOTE-SPLICING",
    "SETQ",
    "DEFUN",
    "LAMBDA",
    "IF",
    "COND",
    "WHILE",
    "REPEAT",
    "FOREACH",
    "VLAX-FOR",
    "PROGN",
    "AND",
    "OR",
    "EVAL",
    "SET",
    "BOUNDP",
    "TRACE",
    "UNTRACE",
    "LET",
    "*ERROR*",
    "/",
    "VLAX-GET-PROPERTY",
    "VLAX-PUT-PROPERTY",
    "VLAX-INVOKE-METHOD",
    "VLAX-COLLECTION-ITEMS",
    "T",
];

pub const SYM_EMPTY: Symbol = Symbol(0);
pub const SYM_QUOTE: Symbol = Symbol(1);
pub const SYM_FUNCTION: Symbol = Symbol(2);
pub const SYM_QUASIQUOTE: Symbol = Symbol(3);
pub const SYM_UNQUOTE: Symbol = Symbol(4);
pub const SYM_UNQUOTE_SPLICING: Symbol = Symbol(5);
pub const SYM_SETQ: Symbol = Symbol(6);
pub const SYM_DEFUN: Symbol = Symbol(7);
pub const SYM_LAMBDA: Symbol = Symbol(8);
pub const SYM_IF: Symbol = Symbol(9);
pub const SYM_COND: Symbol = Symbol(10);
pub const SYM_WHILE: Symbol = Symbol(11);
pub const SYM_REPEAT: Symbol = Symbol(12);
pub const SYM_FOREACH: Symbol = Symbol(13);
pub const SYM_VLAX_FOR: Symbol = Symbol(14);
pub const SYM_PROGN: Symbol = Symbol(15);
pub const SYM_AND: Symbol = Symbol(16);
pub const SYM_OR: Symbol = Symbol(17);
pub const SYM_EVAL: Symbol = Symbol(18);
pub const SYM_SET: Symbol = Symbol(19);
pub const SYM_BOUNDP: Symbol = Symbol(20);
pub const SYM_TRACE: Symbol = Symbol(21);
pub const SYM_UNTRACE: Symbol = Symbol(22);
pub const SYM_LET: Symbol = Symbol(23);
pub const SYM_ERROR: Symbol = Symbol(24);
pub const SYM_SLASH: Symbol = Symbol(25);
pub const SYM_VLAX_GET_PROP: Symbol = Symbol(26);
pub const SYM_VLAX_PUT_PROP: Symbol = Symbol(27);
pub const SYM_VLAX_INVOKE: Symbol = Symbol(28);
pub const SYM_VLAX_COLL_ITEMS: Symbol = Symbol(29);
pub const SYM_T: Symbol = Symbol(30);

struct SymbolInterner {
    map: HashMap<&'static str, u32>,
    names: Vec<&'static str>,
}

fn symbol_interner() -> &'static RwLock<SymbolInterner> {
    static INTERNER: OnceLock<RwLock<SymbolInterner>> = OnceLock::new();
    INTERNER.get_or_init(|| {
        let mut map = HashMap::with_capacity(256);
        let mut names = Vec::with_capacity(256);
        for (i, &s) in PREINTERNED_SYMBOLS.iter().enumerate() {
            map.insert(s, i as u32);
            names.push(s);
        }
        RwLock::new(SymbolInterner { map, names })
    })
}

/// Case-insensitive interned OpenCAD LISP symbol (stored normalized as uppercase).
#[derive(Copy, Clone, Hash, PartialEq, Eq)]
pub struct Symbol(u32);

impl Symbol {
    pub fn new(name: &str) -> Self {
        // Fast stack uppercase path for typical identifiers (<= 64 bytes) avoids heap alloc on hit.
        let bytes = name.as_bytes();
        let mut stack_buf = [0u8; 64];
        let upper_owned: String;
        let upper: &str = if bytes.len() <= stack_buf.len() {
            for (dst, &b) in stack_buf.iter_mut().zip(bytes.iter()) {
                *dst = b.to_ascii_uppercase();
            }
            // SAFETY: ASCII uppercasing preserves valid UTF-8 byte boundaries.
            unsafe { std::str::from_utf8_unchecked(&stack_buf[..bytes.len()]) }
        } else {
            upper_owned = name.to_ascii_uppercase();
            upper_owned.as_str()
        };

        let interner = symbol_interner();
        if let Ok(guard) = interner.read() {
            if let Some(&id) = guard.map.get(upper) {
                return Self(id);
            }
        }

        let mut guard = interner.write().unwrap_or_else(|e| e.into_inner());
        if let Some(&id) = guard.map.get(upper) {
            return Self(id);
        }
        let leaked: &'static str = Box::leak(upper.to_owned().into_boxed_str());
        let id = guard.names.len() as u32;
        guard.names.push(leaked);
        guard.map.insert(leaked, id);
        Self(id)
    }

    #[inline]
    pub fn id(self) -> u32 {
        self.0
    }

    #[inline]
    pub fn as_str(&self) -> &'static str {
        let idx = self.0 as usize;
        if idx < PREINTERNED_SYMBOLS.len() {
            return PREINTERNED_SYMBOLS[idx];
        }
        let guard = symbol_interner().read().unwrap_or_else(|e| e.into_inner());
        guard.names[idx]
    }
}

impl fmt::Debug for Symbol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Symbol({:?})", self.as_str())
    }
}

impl Symbol {
    /// The name as the reference prints it. Symbols are read in one case, but a few built-in
    /// ones keep a lower-case name: `variant`, `safearray`, `:vlax-true`, `:vlax-false`,
    /// `:vlax-null`.
    pub fn print_name(&self) -> &'static str {
        match self.as_str() {
            "VARIANT" => "variant",
            "SAFEARRAY" => "safearray",
            ":VLAX-TRUE" => ":vlax-true",
            ":VLAX-FALSE" => ":vlax-false",
            ":VLAX-NULL" => ":vlax-null",
            name => name,
        }
    }
}

impl fmt::Display for Symbol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.print_name())
    }
}

impl From<&str> for Symbol {
    fn from(s: &str) -> Self {
        Self::new(s)
    }
}

impl From<String> for Symbol {
    fn from(s: String) -> Self {
        Self::new(&s)
    }
}

/// 1-based source span of an S-expression `( ... )` from its opening `(` to closing `)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct ExprSpan {
    pub start_line: u32,
    pub start_col: u32,
    pub end_line: u32,
    pub end_col: u32,
}

struct ExprSpanTable {
    map: HashMap<usize, (Weak<Cons>, ExprSpan, Option<Rc<str>>)>,
    next_prune_at: usize,
}

impl ExprSpanTable {
    fn new() -> Self {
        Self {
            map: HashMap::new(),
            next_prune_at: 4096,
        }
    }
}

thread_local! {
    /// Side-table storing parser `ExprSpan` metadata keyed by `Rc<Cons>` pointer address.
    /// Keeping spans off `Cons` avoids 20+ bytes of overhead on every runtime cons cell while
    /// storing a `Weak<Cons>` ensures freed addresses are never confused with new cells.
    static EXPR_SPANS: RefCell<ExprSpanTable> = RefCell::new(ExprSpanTable::new());

    /// The file whose text is being parsed, kept with the span of each of its expressions.
    static SOURCE_FILE: RefCell<Option<Rc<str>>> = const { RefCell::new(None) };
}

/// Runs `parse` with `file` as the file the parsed expressions come from.
pub(crate) fn with_source_file<R>(file: &str, parse: impl FnOnce() -> R) -> R {
    let before = SOURCE_FILE.with(|f| f.replace(Some(file.into())));
    let parsed = parse();
    SOURCE_FILE.with(|f| *f.borrow_mut() = before);
    parsed
}

/// An immutable Lisp cons cell `(car . cdr)`.
#[derive(Clone, Debug)]
pub struct Cons {
    pub car: Value,
    pub cdr: Value,
}

impl Cons {
    #[inline]
    pub fn new(car: Value, cdr: Value) -> Self {
        Self { car, cdr }
    }
}

impl PartialEq for Cons {
    fn eq(&self, other: &Self) -> bool {
        let mut stack: Vec<(&Value, &Value)> = Vec::new();
        let mut lhs_car = &self.car;
        let mut lhs_cdr = &self.cdr;
        let mut rhs_car = &other.car;
        let mut rhs_cdr = &other.cdr;

        loop {
            match (lhs_car, rhs_car) {
                (Value::Cons(lc), Value::Cons(rc)) => {
                    if !Rc::ptr_eq(lc, rc) {
                        stack.push((lhs_cdr, rhs_cdr));
                        lhs_car = &lc.car;
                        lhs_cdr = &lc.cdr;
                        rhs_car = &rc.car;
                        rhs_cdr = &rc.cdr;
                        continue;
                    }
                }
                (a, b) if a != b => return false,
                _ => {}
            }

            let mut cur_l = lhs_cdr;
            let mut cur_r = rhs_cdr;
            loop {
                match (cur_l, cur_r) {
                    (Value::Cons(lc), Value::Cons(rc)) => {
                        if Rc::ptr_eq(lc, rc) {
                            match stack.pop() {
                                Some((nl, nr)) => {
                                    cur_l = nl;
                                    cur_r = nr;
                                    continue;
                                }
                                None => return true,
                            }
                        }
                        lhs_car = &lc.car;
                        lhs_cdr = &lc.cdr;
                        rhs_car = &rc.car;
                        rhs_cdr = &rc.cdr;
                        break;
                    }
                    (a, b) => {
                        if a != b {
                            return false;
                        }
                        match stack.pop() {
                            Some((nl, nr)) => {
                                cur_l = nl;
                                cur_r = nr;
                            }
                            None => return true,
                        }
                    }
                }
            }
        }
    }
}

impl Drop for Cons {
    fn drop(&mut self) {
        let mut stack = Vec::new();
        if matches!(self.car, Value::Cons(_)) {
            stack.push(std::mem::replace(&mut self.car, Value::Nil));
        }
        let mut curr = std::mem::replace(&mut self.cdr, Value::Nil);
        loop {
            while let Value::Cons(rc) = curr {
                match Rc::try_unwrap(rc) {
                    Ok(mut inner) => {
                        if matches!(inner.car, Value::Cons(_)) {
                            stack.push(std::mem::replace(&mut inner.car, Value::Nil));
                        }
                        curr = std::mem::replace(&mut inner.cdr, Value::Nil);
                    }
                    Err(_) => break,
                }
            }
            match stack.pop() {
                Some(next) => curr = next,
                None => break,
            }
        }
    }
}

/// A user-defined function created by `(defun ...)` or `(lambda ...)`. It keeps no environment:
/// variables have dynamic scope, so a call runs on top of its caller's frame.
#[derive(Clone)]
pub struct UserFunction {
    pub name: Option<Symbol>,
    pub params: Vec<Symbol>,
    pub locals: Vec<Symbol>,
    pub body: Vec<Value>,
}

impl UserFunction {
    pub fn display_name(&self) -> &str {
        self.name.as_ref().map(|s| s.as_str()).unwrap_or("LAMBDA")
    }

    /// Reconstructs the OpenCAD LISP `(DEFUN ...)` or `(LAMBDA ...)` source representation.
    pub fn format_defun(&self) -> String {
        let params_str = self.params.iter().map(|p| p.as_str()).collect::<Vec<_>>().join(" ");
        let locals_str = self.locals.iter().map(|l| l.as_str()).collect::<Vec<_>>().join(" ");
        let arg_list = match (params_str.is_empty(), locals_str.is_empty()) {
            (true, true) => "()".to_string(),
            (false, true) => format!("({})", params_str),
            (true, false) => format!("(/ {})", locals_str),
            (false, false) => format!("({} / {})", params_str, locals_str),
        };
        let body_str = self.body.iter().map(|e| e.to_string()).collect::<Vec<_>>().join(" ");
        if let Some(ref name) = self.name {
            if body_str.is_empty() {
                format!("(DEFUN {} {})", name.as_str(), arg_list)
            } else {
                format!("(DEFUN {} {} {})", name.as_str(), arg_list, body_str)
            }
        } else if body_str.is_empty() {
            format!("(LAMBDA {})", arg_list)
        } else {
            format!("(LAMBDA {} {})", arg_list, body_str)
        }
    }

    /// Formats a call invocation with evaluated arguments: `(FUNC arg1 arg2 ...)`.
    pub fn format_call(&self, args: &[Value]) -> String {
        let name = self.display_name();
        if args.is_empty() {
            format!("({})", name)
        } else {
            let args_str = args.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(" ");
            format!("({} {})", name, args_str)
        }
    }
}

impl fmt::Debug for UserFunction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "#<USUBR :{} ({} / {})>",
            self.name.as_ref().map(|s| s.as_str()).unwrap_or("LAMBDA"),
            self.params.iter().map(|p| p.as_str()).collect::<Vec<_>>().join(" "),
            self.locals.iter().map(|l| l.as_str()).collect::<Vec<_>>().join(" ")
        )
    }
}

impl PartialEq for UserFunction {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
            && self.params == other.params
            && self.locals == other.locals
            && self.body == other.body
    }
}

/// Native built-in primitive function pointer.
pub type NativeFn = Arc<dyn Fn(&[Value], &mut Rc<RefCell<Env>>) -> Result<Value, LispError> + Send + Sync>;

/// Boxed built-in primitive definition (keeps `Value::Subr` to a single 8-byte pointer).
pub struct SubrDef {
    pub name: &'static str,
    pub func: NativeFn,
}

/// A safearray: element type code, bounds per dimension, and the elements in row order
/// (the first dimension outermost). Elements change in place, so every holder sees a fill.
#[derive(Debug)]
pub struct SafeArray {
    pub vt: i64,
    pub bounds: Vec<(i64, i64)>,
    pub items: RefCell<Vec<Value>>,
}

impl SafeArray {
    /// A one-dimensional array from index 0 holding `items`.
    pub fn from_items(vt: i64, items: Vec<Value>) -> Value {
        let upper = items.len() as i64 - 1;
        Value::SafeArray(Rc::new(SafeArray { vt, bounds: vec![(0, upper)], items: RefCell::new(items) }))
    }

    /// The elements as nested lists, one level per dimension.
    pub fn to_list(&self) -> Value {
        fn level(items: &[Value], sizes: &[usize]) -> Value {
            match sizes {
                [] | [_] => Value::from_slice(items),
                [_, rest @ ..] => {
                    let step: usize = rest.iter().product();
                    let rows: Vec<Value> = items.chunks(step.max(1)).map(|c| level(c, rest)).collect();
                    Value::from_slice(&rows)
                }
            }
        }
        let sizes: Vec<usize> = self.bounds.iter().map(|(l, u)| (u - l + 1) as usize).collect();
        level(&self.items.borrow(), &sizes)
    }
}

impl PartialEq for SafeArray {
    fn eq(&self, other: &Self) -> bool {
        self.vt == other.vt && self.bounds == other.bounds && *self.items.borrow() == *other.items.borrow()
    }
}

/// A variant: a value with its type code (vlax-vbLong, vlax-vbString, ...).
#[derive(Debug, Clone, PartialEq)]
pub struct Variant {
    pub vt: i64,
    pub value: Value,
}

/// A number as the variant conversions write it: up to 15 significant digits, no trailing
/// zeros, and an exponent such as `1E+20` for very large or small values.
pub fn variant_number_text(x: f64) -> String {
    if x == 0.0 {
        return "0".to_string();
    }
    let sci = format!("{:.14e}", x);
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
    if !(-4..15).contains(&exp) {
        let sign = if exp < 0 { '-' } else { '+' };
        return format!("{mantissa}E{sign}{:02}", exp.abs());
    }
    let value: f64 = format!("{mantissa}e{exp}").parse().unwrap_or(x);
    let text = format!("{value:.*}", (14 - exp).clamp(0, 20) as usize);
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    }
}

/// An open LISP file descriptor; drops close any unclosed OS stream via `on_drop`.
pub struct FileHandle {
    id: usize,
    on_drop: Option<fn(usize)>,
}

impl FileHandle {
    pub fn new(id: usize, on_drop: Option<fn(usize)>) -> Self {
        Self { id, on_drop }
    }

    pub fn synthetic(id: usize) -> Self {
        Self { id, on_drop: None }
    }

    pub fn id(&self) -> usize {
        self.id
    }
}

impl PartialEq for FileHandle {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl fmt::Debug for FileHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<File: {}>", self.id)
    }
}

impl Drop for FileHandle {
    fn drop(&mut self) {
        if let Some(close) = self.on_drop {
            close(self.id);
        }
    }
}

/// All dynamically typed values in OpenCAD LISP.
#[derive(Clone)]
pub enum Value {
    Nil,
    T,
    Int(i64),
    Real(f64),
    Str(String),
    Sym(Symbol),
    Cons(Rc<Cons>),
    Subr(Arc<SubrDef>),
    USubr(Arc<UserFunction>),
    Ename(u64),
    PickSet(u64),
    /// Array an ActiveX method returns. It is an atom: `vlax-safearray->list` makes the list.
    SafeArray(Rc<SafeArray>),
    /// A typed value for ActiveX calls (`vlax-make-variant`).
    Variant(Rc<Variant>),
    VlaObject(u64),
    File(Rc<FileHandle>),
    CatchError(String),
}

impl Value {
    #[inline]
    pub fn is_truthy(&self) -> bool {
        !matches!(self, Value::Nil)
    }

    #[inline]
    pub fn is_nil(&self) -> bool {
        matches!(self, Value::Nil)
    }

    /// Empty-name symbol returned by 0-argument `(princ)`, `(prin1)`, and `(print)`
    /// for quiet command/script exits (distinct from `nil` per standard OpenCAD LISP).
    #[inline]
    pub fn quiet_symbol() -> Self {
        Value::Sym(SYM_EMPTY)
    }

    /// Returns `true` if this value is the empty-name quiet symbol.
    #[inline]
    pub fn is_quiet_symbol(&self) -> bool {
        matches!(self, Value::Sym(SYM_EMPTY))
    }

    #[inline]
    pub fn car(&self) -> Value {
        match self {
            Value::Cons(c) => c.car.clone(),
            _ => Value::Nil,
        }
    }

    #[inline]
    pub fn cdr(&self) -> Value {
        match self {
            Value::Cons(c) => c.cdr.clone(),
            _ => Value::Nil,
        }
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Nil => "NIL",
            Value::T => "SYM",
            Value::Int(_) => "INT",
            Value::Real(_) => "REAL",
            Value::Str(_) => "STR",
            Value::Sym(_) => "SYM",
            Value::Cons(_) => "LIST",
            Value::Subr(_) => "SUBR",
            Value::USubr(_) => "USUBR",
            Value::Ename(_) => "ENAME",
            Value::PickSet(_) => "PICKSET",
            Value::SafeArray(_) => "SAFEARRAY",
            Value::Variant(_) => "VARIANT",
            Value::VlaObject(_) => "VLA-OBJECT",
            Value::File(_) => "FILE",
            Value::CatchError(_) => "VL-CATCH-ALL-APPLY-ERROR",
        }
    }

    /// Converts a cons chain into a vector of items if it is a proper list.
    pub fn to_vec(&self) -> Option<Vec<Value>> {
        let mut result = Vec::new();
        let mut curr = self;

        while let Value::Cons(cons_rc) = curr {
            result.push(cons_rc.car.clone());
            curr = &cons_rc.cdr;
        }

        if curr.is_nil() {
            Some(result)
        } else {
            None // Dotted pair, not a proper list
        }
    }

    /// Constructs a proper list of Cons cells ending in Nil.
    pub fn from_slice(items: &[Value]) -> Self {
        let mut list = Value::Nil;
        for item in items.iter().rev() {
            list = Value::Cons(Rc::new(Cons::new(item.clone(), list)));
        }
        list
    }

    /// Constructs a proper list of Cons cells ending in Nil, moving elements out of `items`.
    pub fn from_vec(items: Vec<Value>) -> Self {
        let mut list = Value::Nil;
        for item in items.into_iter().rev() {
            list = Value::Cons(Rc::new(Cons::new(item, list)));
        }
        list
    }

    /// Constructs a proper list of Cons cells ending in Nil and attaches `span` to the head cell.
    pub fn from_slice_spanned(items: &[Value], span: ExprSpan) -> Self {
        let list = Self::from_slice(items);
        list.set_expr_span(span);
        list
    }

    /// Constructs a proper list of Cons cells ending in Nil, moving elements, and attaches `span`.
    pub fn from_vec_spanned(items: Vec<Value>, span: ExprSpan) -> Self {
        let list = Self::from_vec(items);
        list.set_expr_span(span);
        list
    }

    /// Returns the source `ExprSpan` attached to the head of this `Cons` list, if any.
    pub fn expr_span(&self) -> Option<ExprSpan> {
        self.source_place().map(|(_, span)| span)
    }

    /// The file this `Cons` list was read from, when it was read from one, and its `ExprSpan`.
    pub fn source_place(&self) -> Option<(Option<Rc<str>>, ExprSpan)> {
        let Value::Cons(c) = self else {
            return None;
        };
        let key = Rc::as_ptr(c) as usize;
        EXPR_SPANS.with(|spans| {
            let table = spans.borrow();
            table.map.get(&key).and_then(|(weak, span, file)| {
                if weak.strong_count() > 0 {
                    Some((file.clone(), *span))
                } else {
                    None
                }
            })
        })
    }

    /// Attaches a source `ExprSpan` to the head `Cons` cell if this value is a `Cons`.
    pub fn set_expr_span(&self, span: ExprSpan) {
        if span.start_line == 0 {
            return;
        }
        if let Value::Cons(c) = self {
            let key = Rc::as_ptr(c) as usize;
            let weak = Rc::downgrade(c);
            EXPR_SPANS.with(|spans| {
                let mut table = spans.borrow_mut();
                if table.map.len() >= table.next_prune_at {
                    table.map.retain(|_, (w, ..)| w.strong_count() > 0);
                    table.next_prune_at = (table.map.len().saturating_mul(2)).max(4096);
                }
                table.map.insert(key, (weak, span, SOURCE_FILE.with(|f| f.borrow().clone())));
            });
        }
    }

    /// Creates a cons cell: (cons car cdr)
    #[inline]
    pub fn cons(car: Value, cdr: Value) -> Self {
        Value::Cons(Rc::new(Cons::new(car, cdr)))
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Value::Nil, Value::Nil) => true,
            (Value::T, Value::T) => true,
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Real(a), Value::Real(b)) => a == b,
            (Value::Int(a), Value::Real(b)) => (*a as f64) == *b,
            (Value::Real(a), Value::Int(b)) => *a == (*b as f64),
            (Value::Str(a), Value::Str(b)) => a == b,
            (Value::Sym(a), Value::Sym(b)) => a == b,
            (Value::Cons(a), Value::Cons(b)) => Rc::ptr_eq(a, b) || **a == **b,
            (Value::Subr(a), Value::Subr(b)) => a.name == b.name,
            (Value::USubr(a), Value::USubr(b)) => a == b,
            (Value::Ename(a), Value::Ename(b)) => a == b,
            (Value::PickSet(a), Value::PickSet(b)) => a == b,
            (Value::SafeArray(a), Value::SafeArray(b)) => Rc::ptr_eq(a, b) || a == b,
            (Value::Variant(a), Value::Variant(b)) => a == b,
            (Value::VlaObject(a), Value::VlaObject(b)) => a == b,
            (Value::File(a), Value::File(b)) => a == b,
            (Value::CatchError(a), Value::CatchError(b)) => a == b,
            _ => false,
        }
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self)
    }
}

thread_local! {
    /// Set while `exact_repr` prints: reals keep every digit.
    static EXACT_REALS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `v` printed with every digit of its reals, for values stored as text and read back
/// (`vlax-ldata-put`), which the six-digit display form would round.
pub fn exact_repr(v: &Value) -> String {
    EXACT_REALS.with(|e| e.set(true));
    let text = v.to_string();
    EXACT_REALS.with(|e| e.set(false));
    text
}

/// A real as the reference prints it: six significant digits, like C's
/// `%g`, but always with a decimal point ("1.0", "1.0e+10", "1.23457e+06").
pub fn format_real(r: f64) -> String {
    if r.is_finite() && EXACT_REALS.with(|e| e.get()) {
        return if r.fract() == 0.0 { format!("{r:.1}") } else { format!("{r}") };
    }
    if r.is_nan() {
        return "NaN".into();
    }
    if r.is_infinite() {
        return if r > 0.0 { "inf.0".into() } else { "-inf.0".into() };
    }
    if r == 0.0 {
        return "0.0".into();
    }
    let sci = format!("{:.5e}", r);
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let keep_point = |t: &str| {
        if !t.contains('.') {
            return format!("{t}.0");
        }
        let t = t.trim_end_matches('0');
        if t.ends_with('.') { format!("{t}0") } else { t.to_string() }
    };
    if !(-4..6).contains(&exp) {
        let sign = if exp < 0 { '-' } else { '+' };
        format!("{}e{}{:02}", keep_point(mantissa), sign, exp.abs())
    } else {
        keep_point(&format!("{:.*}", (5 - exp) as usize, r))
    }
}

/// A string as prin1 writes it: quotes, backslashes and control characters escaped.
pub fn escape_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\u{1b}' => out.push_str("\\e"),
            // Other control characters print as three octal digits.
            c if (c as u32) < 32 || c == '\u{7f}' => out.push_str(&format!("\\{:03o}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Nil => write!(f, "nil"),
            Value::T => write!(f, "T"),
            Value::Int(n) => write!(f, "{}", n),
            Value::Real(r) => f.write_str(&format_real(*r)),
            Value::Str(s) => write!(f, "\"{}\"", escape_string(s)),
            Value::Sym(s) => write!(f, "{}", s),
            Value::Cons(cons_rc) => {
                write!(f, "(")?;
                let mut curr: &Cons = cons_rc;
                let mut first = true;

                loop {
                    if !first {
                        write!(f, " ")?;
                    }
                    write!(f, "{}", curr.car)?;
                    first = false;

                    match &curr.cdr {
                        Value::Nil => break,
                        Value::Cons(next) => curr = next,
                        other => {
                            write!(f, " . {}", other)?;
                            break;
                        }
                    }
                }
                write!(f, ")")
            }
            Value::Subr(subr) => write!(f, "#<SUBR :{{{}}}>", subr.name),
            Value::USubr(u) => write!(f, "{:?}", u),
            Value::Ename(h) => write!(f, "<Entity name: {:08X}>", h),
            Value::PickSet(h) => write!(f, "<Selection set: {:08X}>", h),
            Value::SafeArray(_) => write!(f, "#<safearray...>"),
            Value::Variant(v) => {
                write!(f, "#<variant {} ", v.vt)?;
                match &v.value {
                    _ if v.vt == 1 || v.vt & 8192 != 0 => write!(f, "...")?,
                    Value::Nil => {}
                    Value::Str(s) => write!(f, "{s}")?,
                    Value::Real(r) => write!(f, "{}", variant_number_text(*r))?,
                    Value::Sym(s) if s.as_str() == ":VLAX-TRUE" => write!(f, "-1")?,
                    Value::Sym(s) if s.as_str() == ":VLAX-FALSE" => write!(f, "0")?,
                    other => write!(f, "{other}")?,
                }
                write!(f, ">")
            }
            Value::VlaObject(h) => write!(f, "#<VLA-OBJECT {:08X}>", h),
            Value::File(h) => write!(f, "<File: {}>", h.id()),
            Value::CatchError(msg) => write!(f, "#<VL-CATCH-ALL-APPLY-ERROR: {}>", msg),
        }
    }
}
