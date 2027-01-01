use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use thiserror::Error;

use crate::ast::{ExprSpan, UserFunction, Value};
use crate::env::Env;

#[derive(Error, Debug, Clone, PartialEq)]
pub enum LispError {
    #[error("Syntax error: {0}")]
    Syntax(String),

    #[error("Evaluation error: {0}")]
    Eval(String),

    #[error("Type error: expected {expected}, got {actual}")]
    TypeError {
        expected: &'static str,
        actual: String,
    },

    #[error("Wrong number of arguments: expected {expected}, got {actual}")]
    WrongArgCount {
        expected: &'static str,
        actual: usize,
    },

    #[error("Unbound symbol: {0}")]
    UnboundSymbol(String),

    #[error("Division by zero")]
    DivisionByZero,

    #[error("IO error: {0}")]
    Io(String),

    #[error("CAD error: {0}")]
    Cad(String),

    #[error("Stack overflow: maximum call depth exceeded")]
    StackOverflow,

    #[error("User error: {0}")]
    UserError(String),

    #[error("Quit / Exit")]
    UserExit,

    #[error("Exit with value")]
    ExitWithValue,
}

thread_local! {
    static EXIT_VALUE: RefCell<Option<Value>> = const { RefCell::new(None) };
}

pub fn set_exit_value(val: Value) {
    EXIT_VALUE.with(|slot| *slot.borrow_mut() = Some(val));
}

pub fn take_exit_value() -> Value {
    EXIT_VALUE.with(|slot| slot.borrow_mut().take()).unwrap_or(Value::Nil)
}

impl LispError {
    /// The text a script gets for this error from `vl-catch-all-error-message` and as the
    /// argument of `*error*`, worded as the reference words it so that handlers matching on it
    /// (`"*quit / exit abort*"`, `"bad argument type*"`) work.
    pub fn reference_message(&self) -> String {
        match self {
            LispError::TypeError { expected, actual } => {
                format!("bad argument type: {}{}", argument_test(expected), actual)
            }
            LispError::WrongArgCount { expected, actual } => {
                let least = expected
                    .split(|c: char| !c.is_ascii_digit())
                    .find(|w| !w.is_empty())
                    .and_then(|w| w.parse::<usize>().ok())
                    .unwrap_or(0);
                if *actual < least { "too few arguments" } else { "too many arguments" }.to_string()
            }
            LispError::UnboundSymbol(name) => format!("no function definition: {name}"),
            LispError::DivisionByZero => "divide by zero".to_string(),
            LispError::UserExit => "quit / exit abort".to_string(),
            LispError::ExitWithValue => "exit with value".to_string(),
            LispError::Syntax(msg)
            | LispError::Eval(msg)
            | LispError::Io(msg)
            | LispError::Cad(msg)
            | LispError::UserError(msg) => msg.clone(),
            other => other.to_string(),
        }
    }
}

/// The reference's name for the test an argument failed, from what the primitive expected,
/// with the separator the reference puts before the value.
fn argument_test(expected: &str) -> &'static str {
    let e = expected.to_ascii_lowercase();
    if e == "cons" {
        "consp "
    } else if e.starts_with("list of") || e == "list" || e == "association list" {
        "listp "
    } else if e.contains("point") {
        "2D/3D point: "
    } else if e.contains("pickset") {
        "lselsetp "
    } else if e.contains("vla-object") {
        "VLA-OBJECT "
    } else if e.split(|c: char| !c.is_ascii_alphabetic()).any(|w| w == "ename" || w == "enames") {
        "lentityp "
    } else if e.contains("file descriptor") {
        "streamp "
    } else if e.contains("string or symbol") || e.contains("string/symbol") || e == "char set string" || e == "new string" {
        "(or stringp symbolp): "
    } else if e.contains("integer") {
        "fixnump: "
    } else if e.contains("number") || e.contains("real") || e.contains("angle") {
        "numberp: "
    } else if e.contains("symbol") {
        "symbolp "
    } else if e.contains("string") {
        "stringp "
    } else if e.contains("list") {
        "listp "
    } else {
        ""
    }
}

/// Represents a single user-function (`defun` / `lambda`) frame in an OpenCAD LISP call stack.
#[derive(Debug, Clone, PartialEq)]
pub struct ErrorFrame {
    pub func_name: String,
    pub call_expr: String,
    pub defun_source: String,
}

/// Rich diagnostic context captured when an OpenCAD LISP error occurs.
#[derive(Debug, Clone, PartialEq)]
pub struct ErrorDiagnostic {
    pub error: LispError,
    pub primitive: Option<String>,
    pub failing_expr: Option<String>,
    pub place: Option<ErrorPlace>,
    pub frames: Vec<ErrorFrame>,
}

/// Where the innermost failing expression stands in its source.
#[derive(Debug, Clone, PartialEq)]
pub struct ErrorPlace {
    /// The loaded file; `None` for typed code and the editor's.
    pub file: Option<String>,
    /// From 1; `None` when the file could not be read as LISP (the message names the line).
    pub line: Option<u32>,
}

impl ErrorDiagnostic {
    pub fn new(error: LispError) -> Self {
        Self {
            error,
            primitive: None,
            failing_expr: None,
            place: None,
            frames: Vec::new(),
        }
    }

    /// The place for the user: `tools.lsp, line 12`. One typed line has none.
    /// `full` gives the whole path of the file.
    fn place_text(&self, full: bool) -> Option<String> {
        let place = self.place.as_ref()?;
        let file = place.file.as_deref().map(|file| {
            if full { file } else { file.rsplit(['/', '\\']).next().unwrap_or(file) }
        });
        match (file, place.line) {
            (Some(file), Some(line)) => Some(format!("{file}, line {line}")),
            (Some(file), None) => Some(file.to_string()),
            (None, Some(line)) if line > 1 => Some(format!("line {line}")),
            _ => None,
        }
    }

    /// Formats the primary error headline, incorporating the built-in or special-form name if known.
    pub fn headline(&self) -> String {
        if let Some(ref prim) = self.primitive {
            match &self.error {
                LispError::TypeError { expected, actual } => {
                    format!("Type error in {prim}: expected {expected}, got {actual}")
                }
                LispError::WrongArgCount { expected, actual } => {
                    format!("Wrong number of arguments in {prim}: expected {expected}, got {actual}")
                }
                LispError::DivisionByZero => {
                    format!("Division by zero in {prim}")
                }
                LispError::Cad(msg) => {
                    format!("CAD error in {prim}: {msg}")
                }
                LispError::Eval(msg) => {
                    format!("Evaluation error in {prim}: {msg}")
                }
                LispError::Io(msg) => {
                    format!("IO error in {prim}: {msg}")
                }
                other => other.to_string(),
            }
        } else {
            self.error.to_string()
        }
    }

    /// Formats the diagnostic detail lines (failing expression, offending function definition, and call stack).
    pub fn detail_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(ref expr) = self.failing_expr {
            lines.push(format!("; in expression: {expr}"));
        }
        if let Some(place) = self.place_text(true) {
            lines.push(format!("; at:            {place}"));
        }
        if !self.frames.is_empty() {
            let f0 = &self.frames[0];
            lines.push(format!("; in function:   {}", f0.call_expr));
            lines.push(format!("; definition:    {}", f0.defun_source));

            let max_extra = 10;
            for f in self.frames.iter().skip(1).take(max_extra) {
                lines.push(format!("; called from:   {}", f.call_expr));
            }
            if self.frames.len() > 1 + max_extra {
                lines.push(format!(
                    "; ... ({} more stack frames)",
                    self.frames.len() - (1 + max_extra)
                ));
            }
        }
        lines
    }

    /// Formats a concise single-line summary for the CAD command line showing only the function that errored.
    pub fn format_cmdline(&self) -> String {
        let head = self.headline();
        let text = match (self.frames.first(), self.failing_expr.as_deref()) {
            (Some(frame), Some(expr)) => {
                format!("in {}: {} [{}]", frame.func_name, head, expr)
            }
            (Some(frame), None) => {
                format!("in {}: {}", frame.func_name, head)
            }
            (None, Some(expr)) => {
                format!("{} [{}]", head, expr)
            }
            (None, None) => head,
        };
        match self.place_text(false) {
            Some(place) => format!("{text} ({place})"),
            None => text,
        }
    }

    /// Formats the complete multi-line diagnostic report.
    pub fn format_full(&self) -> String {
        let mut out = self.headline();
        for line in self.detail_lines() {
            out.push('\n');
            out.push_str(&line);
        }
        out
    }
}

#[derive(Default)]
pub(crate) struct UnwindState {
    primitive: Option<String>,
    failing_expr: Option<String>,
    place: Option<ErrorPlace>,
    frames: Vec<ErrorFrame>,
}

#[derive(Clone)]
struct ActiveCallEntry {
    user_fn: Arc<UserFunction>,
    arg_start: usize,
    arg_len: usize,
}

#[derive(Default)]
struct ActiveCallStack {
    frames: Vec<ActiveCallEntry>,
    arg_values: Vec<Value>,
}

thread_local! {
    static UNWIND_STATE: RefCell<UnwindState> = RefCell::new(UnwindState::default());
    static LAST_DIAGNOSTIC: RefCell<Option<ErrorDiagnostic>> = const { RefCell::new(None) };
    static ACTIVE_CALL_STACK: RefCell<ActiveCallStack> = RefCell::new(ActiveCallStack::default());
    static TRACED_FUNCTIONS: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static DEBUG_SEXPR_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static THREAD_DEBUG_ENABLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Clears any in-flight unwind state before starting a new evaluation or after catching an error.
pub fn clear_unwind_state() {
    UNWIND_STATE.with(|s| {
        *s.borrow_mut() = UnwindState::default();
    });
    EXIT_VALUE.with(|slot| {
        *slot.borrow_mut() = None;
    });
}

/// Sets the in-flight unwind state aside while `*error*` runs.
pub(crate) fn take_unwind_state() -> UnwindState {
    UNWIND_STATE.with(|s| std::mem::take(&mut *s.borrow_mut()))
}

pub(crate) fn restore_unwind_state(state: UnwindState) {
    UNWIND_STATE.with(|s| *s.borrow_mut() = state);
}

/// Records the built-in or special form name if none has been recorded for the current unwinding error.
#[inline(never)]
pub fn record_error_primitive(name: &str) {
    UNWIND_STATE.with(|s| {
        let mut st = s.borrow_mut();
        if st.primitive.is_none() {
            st.primitive = Some(name.to_string());
        }
    });
}

/// Records the innermost failing S-expression if none has been recorded for the current unwinding error.
#[inline(never)]
pub fn record_failing_expr(expr: &Value) {
    UNWIND_STATE.with(|s| {
        let mut st = s.borrow_mut();
        if st.failing_expr.is_none() {
            st.failing_expr = Some(expr.to_string());
        }
    });
}

/// Records where the innermost failing expression with a place in a source stands, if none has been
/// recorded for the current unwinding error.
#[inline(never)]
pub fn record_error_place(expr: &Value) {
    UNWIND_STATE.with(|s| {
        let mut st = s.borrow_mut();
        if st.place.is_none() {
            st.place = expr.source_place().map(|(file, span)| ErrorPlace {
                file: file.map(|f| f.to_string()),
                line: Some(span.start_line),
            });
        }
    });
}

/// Records the file that could not be read as LISP.
pub(crate) fn record_unreadable_file(file: &str) {
    UNWIND_STATE.with(|s| {
        s.borrow_mut().place = Some(ErrorPlace { file: Some(file.to_string()), line: None });
    });
}

/// Appends a user-function call frame to the unwinding error backtrace.
#[inline(never)]
pub fn record_error_frame(user_fn: &UserFunction, args: &[Value]) {
    let frame = ErrorFrame {
        func_name: user_fn.display_name().to_string(),
        call_expr: user_fn.format_call(args),
        defun_source: user_fn.format_defun(),
    };
    UNWIND_STATE.with(|s| {
        s.borrow_mut().frames.push(frame);
    });
}

/// Finalizes the unwinding error state into `LAST_DIAGNOSTIC` and returns it.
pub fn finalize_error_diagnostic(err: &LispError) -> ErrorDiagnostic {
    let diag = UNWIND_STATE.with(|s| {
        let mut st = s.borrow_mut();
        ErrorDiagnostic {
            error: err.clone(),
            primitive: st.primitive.take(),
            failing_expr: st.failing_expr.take(),
            place: st.place.take(),
            frames: std::mem::take(&mut st.frames),
        }
    });
    LAST_DIAGNOSTIC.with(|d| {
        *d.borrow_mut() = Some(diag.clone());
    });
    diag
}

/// Puts the last finalized diagnostic back in flight for the code around it.
pub(crate) fn resume_unwind() {
    if let Some(diag) = get_last_error_diagnostic() {
        restore_unwind_state(UnwindState {
            primitive: diag.primitive,
            failing_expr: diag.failing_expr,
            place: diag.place,
            frames: diag.frames,
        });
    }
}

/// Retrieves the most recently finalized `ErrorDiagnostic` on this thread.
pub fn get_last_error_diagnostic() -> Option<ErrorDiagnostic> {
    LAST_DIAGNOSTIC.with(|d| d.borrow().clone())
}

/// Pushes an active call frame onto the live execution stack (used by `vl-bt` and `trace`).
/// Stores argument values in a single contiguous thread-local buffer to avoid per-call `Vec` allocations.
#[inline]
pub fn push_active_call(user_fn: Arc<UserFunction>, args: &[Value]) {
    ACTIVE_CALL_STACK.with(|stack| {
        let mut st = stack.borrow_mut();
        let arg_start = st.arg_values.len();
        st.arg_values.extend_from_slice(args);
        st.frames.push(ActiveCallEntry {
            user_fn,
            arg_start,
            arg_len: args.len(),
        });
    });
}

/// Pops the top call frame from the live execution stack.
#[inline]
pub fn pop_active_frame() {
    ACTIVE_CALL_STACK.with(|stack| {
        let mut st = stack.borrow_mut();
        if let Some(entry) = st.frames.pop() {
            st.arg_values.truncate(entry.arg_start);
        }
    });
}

/// Returns a snapshot of the current active call stack (from innermost to outermost).
pub fn get_active_call_stack() -> Vec<ErrorFrame> {
    ACTIVE_CALL_STACK.with(|stack| {
        let st = stack.borrow();
        st.frames
            .iter()
            .rev()
            .map(|ac| {
                let slice = &st.arg_values[ac.arg_start..ac.arg_start + ac.arg_len];
                ErrorFrame {
                    func_name: ac.user_fn.display_name().to_string(),
                    call_expr: ac.user_fn.format_call(slice),
                    defun_source: ac.user_fn.format_defun(),
                }
            })
            .collect()
    })
}

/// Returns the current active call depth.
pub fn active_call_depth() -> usize {
    ACTIVE_CALL_STACK.with(|stack| stack.borrow().frames.len())
}

/// Enables tracing for a function symbol (normalized uppercase).
pub fn trace_function(name: &str) {
    TRACED_FUNCTIONS.with(|set| {
        set.borrow_mut().insert(name.to_ascii_uppercase());
    });
}

/// Disables tracing for a function symbol (normalized uppercase).
pub fn untrace_function(name: &str) {
    TRACED_FUNCTIONS.with(|set| {
        set.borrow_mut().remove(&name.to_ascii_uppercase());
    });
}

/// Disables tracing for all functions and returns the list of previously traced names.
pub fn untrace_all() -> Vec<String> {
    TRACED_FUNCTIONS.with(|set| {
        let mut v: Vec<String> = set.borrow_mut().drain().collect();
        v.sort();
        v
    })
}

/// Fast check whether any function is currently being traced.
#[inline]
pub fn has_traced_functions() -> bool {
    TRACED_FUNCTIONS.with(|set| !set.borrow().is_empty())
}

/// Checks whether a function symbol is currently traced.
pub fn is_function_traced(name: &str) -> bool {
    TRACED_FUNCTIONS.with(|set| {
        let guard = set.borrow();
        !guard.is_empty() && guard.contains(&name.to_ascii_uppercase())
    })
}

/// Stepping mode for the OpenCAD LISP S-expression debugger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DebugStepMode {
    #[default]
    None,
    StepInto,
    StepOver {
        max_depth: usize,
    },
    StepOut {
        max_depth: usize,
    },
}

/// Action returned by the IDE debugger when resuming from a pause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebugResumeAction {
    Continue,
    StepInto,
    StepOver,
    StepOut,
    Stop,
}

/// Distinguishes between entering an S-expression and returning from an evaluated S-expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebugEventKind {
    Entry,
    Return,
}

/// Information passed to the debugger callback when evaluation pauses at an S-expression.
#[derive(Debug, Clone)]
pub struct DebugPauseInfo {
    pub span: ExprSpan,
    pub expr_preview: String,
    pub eval_depth: usize,
    pub locals: Vec<(String, String, String)>,
    pub stack: Vec<(String, usize)>,
    pub event_kind: DebugEventKind,
    pub return_value: Option<String>,
}

pub type DebugPauseCallback = Arc<dyn Fn(&DebugPauseInfo) -> DebugResumeAction + Send + Sync>;

#[derive(Default)]
struct DebuggerState {
    breakpoints: HashSet<(u32, u32)>,
    step_mode: DebugStepMode,
    callback: Option<DebugPauseCallback>,
}

static DEBUG_HOOK_ENABLED: AtomicBool = AtomicBool::new(false);
static DEBUGGER_STATE: OnceLock<Mutex<DebuggerState>> = OnceLock::new();

fn debugger_state() -> &'static Mutex<DebuggerState> {
    DEBUGGER_STATE.get_or_init(|| Mutex::new(DebuggerState::default()))
}

fn update_debug_enabled_flag(st: &DebuggerState) {
    let active = st.callback.is_some()
        && (!st.breakpoints.is_empty() || st.step_mode != DebugStepMode::None);
    DEBUG_HOOK_ENABLED.store(active, Ordering::Relaxed);
}

/// Fast check for whether the S-expression debugger hook is active on the current thread.
#[inline(always)]
pub fn is_debug_hook_enabled() -> bool {
    DEBUG_HOOK_ENABLED.load(Ordering::Relaxed) && THREAD_DEBUG_ENABLED.with(|c| c.get())
}

/// Registers or clears the callback invoked when the evaluator pauses at a breakpoint or step,
/// and enables/disables debugging on the calling evaluator thread.
pub fn set_debug_pause_callback(cb: Option<DebugPauseCallback>) {
    THREAD_DEBUG_ENABLED.with(|c| c.set(cb.is_some()));
    let mut st = debugger_state().lock().unwrap();
    st.callback = cb;
    update_debug_enabled_flag(&st);
}

/// Replaces the active set of parenthesis breakpoints `(1-based line, 1-based col)`.
pub fn set_debug_breakpoints(bps: Vec<(u32, u32)>) {
    let mut st = debugger_state().lock().unwrap();
    st.breakpoints = bps.into_iter().collect();
    update_debug_enabled_flag(&st);
}

/// Sets the current S-expression stepping mode (`None`, `StepInto`, `StepOver`, `StepOut`).
pub fn set_debug_step_mode(mode: DebugStepMode) {
    let mut st = debugger_state().lock().unwrap();
    st.step_mode = mode;
    update_debug_enabled_flag(&st);
}

/// Enters an S-expression during debugging, incrementing the thread-local S-expression depth
/// and pausing if a breakpoint or step condition matches.
#[inline(never)]
pub fn debug_enter_cons(expr: &Value, env: &Rc<RefCell<Env>>) -> Result<bool, LispError> {
    let Some(span) = expr.expr_span() else {
        return Ok(false);
    };
    if span.start_line == 0 || span.start_col == 0 {
        return Ok(false);
    }
    let depth = DEBUG_SEXPR_DEPTH.with(|d| {
        let cur = d.get();
        d.set(cur + 1);
        cur
    });
    if let Err(e) = check_debug_pause(expr, span, env, depth, DebugEventKind::Entry, None) {
        DEBUG_SEXPR_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
        return Err(e);
    }
    Ok(true)
}

/// Decrements the thread-local S-expression depth without pausing (e.g. on error).
#[inline(never)]
pub fn debug_pop_depth() {
    DEBUG_SEXPR_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
}

/// Invoked when an evaluated S-expression completes successfully, pausing if stepping.
#[inline(never)]
pub fn debug_exit_cons(
    expr: &Value,
    result: &Value,
    env: &Rc<RefCell<Env>>,
) -> Result<(), LispError> {
    let depth = DEBUG_SEXPR_DEPTH.with(|d| {
        let cur = d.get().saturating_sub(1);
        d.set(cur);
        cur
    });
    let Some(span) = expr.expr_span() else {
        return Ok(());
    };
    if span.start_line == 0 || span.start_col == 0 {
        return Ok(());
    }
    check_debug_pause(expr, span, env, depth, DebugEventKind::Return, Some(result))
}

/// Checks if the evaluator should pause before or after evaluating `expr` at `span` and `depth`.
#[inline(never)]
pub fn check_debug_pause(
    expr: &Value,
    span: ExprSpan,
    env: &Rc<RefCell<Env>>,
    depth: usize,
    event_kind: DebugEventKind,
    return_val: Option<&Value>,
) -> Result<(), LispError> {
    if span.start_line == 0 || span.start_col == 0 {
        return Ok(());
    }

    // Check if the expression is a top-level (DEFUN ...) or (DEFUN-Q ...) definition
    let is_defun_form = match expr.car() {
        Value::Sym(s) => s.as_str() == "DEFUN" || s.as_str() == "DEFUN-Q",
        _ => false,
    };

    let cb_opt = {
        let st = debugger_state().lock().unwrap();
        let Some(ref cb) = st.callback else {
            return Ok(());
        };
        let is_bp = matches!(event_kind, DebugEventKind::Entry)
            && st.breakpoints.contains(&(span.start_line, span.start_col));
        let should_step = !is_defun_form
            && match st.step_mode {
                DebugStepMode::None => false,
                DebugStepMode::StepInto => true,
                DebugStepMode::StepOver { max_depth } => match event_kind {
                    DebugEventKind::Entry => depth <= max_depth,
                    DebugEventKind::Return => depth < max_depth,
                },
                DebugStepMode::StepOut { max_depth } => match event_kind {
                    DebugEventKind::Entry => depth < max_depth,
                    DebugEventKind::Return => depth <= max_depth,
                },
            };
        if is_bp || should_step {
            Some(cb.clone())
        } else {
            None
        }
    };

    if let Some(cb) = cb_opt {
        let locals = Env::inspect_locals(env);
        let stack: Vec<(String, usize)> = ACTIVE_CALL_STACK.with(|s| {
            s.borrow()
                .frames
                .iter()
                .rev()
                .map(|ac| (ac.user_fn.display_name().to_string(), span.start_line as usize))
                .collect()
        });
        let preview = if let Some(ret) = return_val {
            format!("{} => {}", expr, ret)
        } else {
            expr.to_string()
        };
        let info = DebugPauseInfo {
            span,
            expr_preview: preview,
            eval_depth: depth,
            locals,
            stack,
            event_kind,
            return_value: return_val.map(|v| v.to_string()),
        };
        let action = cb(&info);
        let mut st = debugger_state().lock().unwrap();
        match action {
            DebugResumeAction::Continue => {
                st.step_mode = DebugStepMode::None;
                update_debug_enabled_flag(&st);
            }
            DebugResumeAction::StepInto => {
                st.step_mode = DebugStepMode::StepInto;
                update_debug_enabled_flag(&st);
            }
            DebugResumeAction::StepOver => {
                st.step_mode = DebugStepMode::StepOver { max_depth: depth };
                update_debug_enabled_flag(&st);
            }
            DebugResumeAction::StepOut => {
                st.step_mode = DebugStepMode::StepOut { max_depth: depth };
                update_debug_enabled_flag(&st);
            }
            DebugResumeAction::Stop => {
                st.step_mode = DebugStepMode::None;
                update_debug_enabled_flag(&st);
                return Err(LispError::UserExit);
            }
        }
    }

    Ok(())
}
