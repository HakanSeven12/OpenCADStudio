use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::rc::Rc;
use std::sync::Arc;

use crate::ast::{SubrDef, Symbol, Value};
use crate::error::LispError;

/// Fast non-cryptographic multiplicative hasher tailored for interned `Symbol(u32)` keys.
#[derive(Default)]
pub struct SymHasher(u64);

impl Hasher for SymHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut h = self.0;
        for &b in bytes {
            h = (h.rotate_left(5) ^ (b as u64)).wrapping_mul(0x517cc1b727220a95);
        }
        self.0 = h;
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.0 = (i as u64).wrapping_mul(0x517cc1b727220a95);
    }
}

pub type SymMap<V> = HashMap<Symbol, V, BuildHasherDefault<SymHasher>>;

thread_local! {
    /// Pool of reusable local binding vectors so `defun`/`lambda` calls avoid
    /// allocating a fresh binding container on the heap.
    static LOCAL_FRAME_POOL: RefCell<Vec<Vec<(Symbol, Value)>>> = const { RefCell::new(Vec::new()) };

    /// How many live local frames bind each symbol, by symbol number. A name with none is
    /// looked up in the globals at once, however deep the calls are.
    static LOCAL_COUNTS: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

fn count_local(sym: Symbol) {
    LOCAL_COUNTS.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() <= sym.id() as usize {
            c.resize(sym.id() as usize + 1, 0);
        }
        c[sym.id() as usize] += 1;
    });
}

fn uncount_locals(entries: &[(Symbol, Value)]) {
    // The counts may be gone already when the thread ends.
    let _ = LOCAL_COUNTS.try_with(|c| {
        let mut c = c.borrow_mut();
        for (sym, _) in entries {
            c[sym.id() as usize] -= 1;
        }
    });
}

#[inline]
fn is_local_somewhere(sym: Symbol) -> bool {
    LOCAL_COUNTS
        .try_with(|c| c.borrow().get(sym.id() as usize).is_some_and(|n| *n > 0))
        .unwrap_or(true)
}

/// Variable bindings storage for an `Env` frame:
/// - `Global` uses a fast `SymMap` for large top-level symbol tables.
/// - `Local` uses a compact contiguous `Vec<(Symbol, Value)>` for small function/let frames,
///   where linear scanning of 4-byte interned `u32` IDs beats hashing and avoids `HashMap` allocation.
pub enum EnvBindings {
    Global(SymMap<Value>),
    Local(Vec<(Symbol, Value)>),
}

impl EnvBindings {
    #[inline]
    pub fn get(&self, sym: &Symbol) -> Option<&Value> {
        match self {
            Self::Global(map) => map.get(sym),
            Self::Local(entries) => {
                for (k, v) in entries {
                    if k == sym {
                        return Some(v);
                    }
                }
                None
            }
        }
    }

    #[inline]
    pub fn contains_key(&self, sym: &Symbol) -> bool {
        match self {
            Self::Global(map) => map.contains_key(sym),
            Self::Local(entries) => entries.iter().any(|(k, _)| k == sym),
        }
    }

    #[inline]
    pub fn insert(&mut self, sym: Symbol, val: Value) {
        match self {
            Self::Global(map) => {
                map.insert(sym, val);
            }
            Self::Local(entries) => {
                for (k, v) in entries.iter_mut() {
                    if *k == sym {
                        *v = val;
                        return;
                    }
                }
                entries.push((sym, val));
                count_local(sym);
            }
        }
    }

    /// Appends a freshly bound parameter or local variable when the caller knows
    /// duplicate names should still update in place if repeated in a param list.
    #[inline]
    pub fn bind_fresh(&mut self, sym: Symbol, val: Value) {
        self.insert(sym, val);
    }

    pub fn keys(&self) -> EnvKeys<'_> {
        match self {
            Self::Global(map) => EnvKeys::Global(map.keys()),
            Self::Local(entries) => EnvKeys::Local(entries.iter()),
        }
    }
}

pub enum EnvKeys<'a> {
    Global(std::collections::hash_map::Keys<'a, Symbol, Value>),
    Local(std::slice::Iter<'a, (Symbol, Value)>),
}

impl<'a> Iterator for EnvKeys<'a> {
    type Item = &'a Symbol;

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Global(it) => it.next(),
            Self::Local(it) => it.next().map(|(k, _)| k),
        }
    }
}

pub struct Env {
    pub bindings: EnvBindings,
    /// The frame of the caller (or of the form around a `let`); none for the globals.
    pub parent: Option<Rc<RefCell<Env>>>,
    /// The globals, for a local frame.
    root: Option<Rc<RefCell<Env>>>,
    pub command_hook: Option<Arc<dyn Fn(&str)>>,
    pub unregister_command_hook: Option<Arc<dyn Fn(&str)>>,
}

impl Drop for Env {
    fn drop(&mut self) {
        if let EnvBindings::Local(entries) = &mut self.bindings {
            uncount_locals(entries);
            entries.clear();
            let buf = std::mem::take(entries);
            if buf.capacity() > 0 && buf.capacity() <= 64 {
                let _ = LOCAL_FRAME_POOL.try_with(|pool| {
                    let mut p = pool.borrow_mut();
                    if p.len() < 128 {
                        p.push(buf);
                    }
                });
            }
        }
    }
}

impl Env {
    pub fn new() -> Rc<RefCell<Self>> {
        Rc::new(RefCell::new(Self {
            bindings: EnvBindings::Global(SymMap::default()),
            parent: None,
            root: None,
            command_hook: None,
            unregister_command_hook: None,
        }))
    }

    pub fn with_parent(parent: Rc<RefCell<Env>>) -> Rc<RefCell<Self>> {
        Self::with_parent_capacity(parent, 0)
    }

    pub fn with_parent_capacity(parent: Rc<RefCell<Env>>, capacity: usize) -> Rc<RefCell<Self>> {
        let mut entries = LOCAL_FRAME_POOL
            .with(|pool| pool.borrow_mut().pop())
            .unwrap_or_default();
        if entries.capacity() < capacity {
            entries.reserve(capacity - entries.len());
        }
        let root = parent.borrow().root.clone().unwrap_or_else(|| parent.clone());
        Rc::new(RefCell::new(Self {
            bindings: EnvBindings::Local(entries),
            parent: Some(parent),
            root: Some(root),
            command_hook: None,
            unregister_command_hook: None,
        }))
    }

    /// The value of `sym` in the nearest frame that binds it, else the global one.
    #[inline]
    pub fn get(&self, sym: &Symbol) -> Option<Value> {
        let Some(root) = &self.root else {
            return self.bindings.get(sym).cloned();
        };
        if is_local_somewhere(*sym) {
            if let Some(val) = self.bindings.get(sym) {
                return Some(val.clone());
            }
            // A loop, not a recursion: the chain is as long as the calls are deep.
            let mut next = self.parent.clone();
            while let Some(frame) = next {
                let frame = frame.borrow();
                if let Some(val) = frame.bindings.get(sym) {
                    return Some(val.clone());
                }
                next = frame.parent.clone();
            }
            return None;
        }
        root.borrow().bindings.get(sym).cloned()
    }

    #[inline]
    pub fn set_local(&mut self, sym: Symbol, val: Value) {
        self.bindings.insert(sym, val);
    }

    /// Walks up to the root environment to retrieve the registered command hook (if any).
    pub fn root_command_hook(&self) -> Option<Arc<dyn Fn(&str)>> {
        if let Some(ref hook) = self.command_hook {
            return Some(hook.clone());
        }
        self.root.as_ref().and_then(|root| root.borrow().command_hook.clone())
    }

    /// Resolves which `Env` frame `SETQ` should write `sym` into: the nearest
    /// ancestor already binding `sym`, or the root (global) environment if none.
    pub fn resolve_setq_target(env_rc: &Rc<RefCell<Env>>, sym: &Symbol) -> Rc<RefCell<Env>> {
        if !is_local_somewhere(*sym) {
            return env_rc.borrow().root.clone().unwrap_or_else(|| env_rc.clone());
        }
        let mut curr = Some(env_rc.clone());
        let mut root = env_rc.clone();
        while let Some(e) = curr {
            let next = {
                let b = e.borrow();
                if b.bindings.contains_key(sym) {
                    drop(b);
                    return e;
                }
                b.parent.clone()
            };
            root = e;
            curr = next;
        }
        root
    }

    /// Sets variable matching OpenCAD LISP `SETQ` semantics:
    /// Walks up the environment chain. If symbol is bound in an ancestor, updates it there;
    /// otherwise in OpenCAD LISP semantics, undeclared symbols are global, so bind it at the root environment!
    pub fn setq(env_rc: &Rc<RefCell<Env>>, sym: Symbol, val: Value) {
        let is_callable = crate::eval::is_callable_value(&val);
        let target = Self::resolve_setq_target(env_rc, &sym);
        let is_global = {
            let mut guard = target.borrow_mut();
            let is_global = guard.parent.is_none();
            guard.bindings.insert(sym, val);
            is_global
        };
        if is_global {
            if let Some(cmd_name) = sym.as_str().strip_prefix("C:") {
                if !cmd_name.is_empty() {
                    let hook = {
                        let guard = target.borrow();
                        if is_callable {
                            guard.command_hook.clone()
                        } else {
                            guard.unregister_command_hook.clone()
                        }
                    };
                    if let Some(hook) = hook {
                        hook(cmd_name);
                    }
                }
            }
        }
    }

    pub fn def_subr<F>(&mut self, name: &'static str, func: F)
    where
        F: Fn(&[Value], &mut Rc<RefCell<Env>>) -> Result<Value, LispError> + Send + Sync + 'static,
    {
        let sym = Symbol::new(name);
        let val = Value::Subr(Arc::new(SubrDef {
            name,
            func: Arc::new(func),
        }));
        self.bindings.insert(sym, val);
    }

    /// Collects variable bindings `(name, type_name, value_str)` from the current environment
    /// and its ancestors (excluding built-in `Subr`s, `USubr`s, and standard constants).
    pub fn inspect_locals(env_rc: &Rc<RefCell<Env>>) -> Vec<(String, String, String)> {
        let mut seen = std::collections::HashSet::new();
        let mut locals = Vec::new();
        let mut globals = Vec::new();

        let mut curr = Some(env_rc.clone());
        while let Some(e) = curr {
            let borrow = e.borrow();
            let is_root = borrow.parent.is_none();
            let mut frame_vars: Vec<(String, String, String)> = Vec::new();

            let mut visit = |sym: &Symbol, val: &Value| {
                let name = sym.as_str();
                if matches!(val, Value::Subr(_) | Value::USubr(_)) {
                    return;
                }
                if is_root && matches!(name, "PI" | "T" | "NIL" | "PAUSE") {
                    return;
                }
                if seen.insert(*sym) {
                    frame_vars.push((
                        name.to_string(),
                        val.type_name().to_string(),
                        val.to_string(),
                    ));
                }
            };

            match &borrow.bindings {
                EnvBindings::Global(map) => {
                    for (sym, val) in map {
                        visit(sym, val);
                    }
                }
                EnvBindings::Local(entries) => {
                    for (sym, val) in entries {
                        visit(sym, val);
                    }
                }
            }

            frame_vars.sort_by(|a, b| a.0.cmp(&b.0));
            if is_root {
                globals.extend(frame_vars);
            } else {
                locals.extend(frame_vars);
            }
            curr = borrow.parent.clone();
        }

        locals.extend(globals);
        locals
    }
}
