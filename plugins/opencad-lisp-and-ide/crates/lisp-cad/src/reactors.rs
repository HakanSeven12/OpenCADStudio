//! Reactors (`vlr-`): objects that hold callbacks for named events. The host side
//! tells this module when an event happens ([`fire_editor`], [`fire_object`]);
//! the reactors registered for it then run their callbacks.
//!
//! All LISP runs on one thread, so the registry is thread-local. A reactor belongs
//! to the scope (document) it was made in: the host sets the scope before each task
//! with [`set_scope`], and listing and firing see only that scope's reactors.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use lisp_core::{Env, LispError, Symbol, Value};

/// Reactor handles: a synthetic range of their own (see `activex::is_synthetic_vla_handle`).
pub const REACTOR_PREFIX: u64 = crate::handle_space::REACTOR;

/// Every reactor type, as its constructor and `vlr-type` name it.
const KINDS: [&str; 19] = [
    "ACDB",
    "COMMAND",
    "DEEPCLONE",
    "DOCMANAGER",
    "DWG",
    "DXF",
    "EDITOR",
    "INSERT",
    "LINKER",
    "LISP",
    "MISCELLANEOUS",
    "MOUSE",
    "OBJECT",
    "SYSVAR",
    "TOOLBAR",
    "UNDO",
    "WBLOCK",
    "WINDOW",
    "XREF",
];

/// The events this host sends, per reactor type (`vlr-reaction-names`).
const EVENTS: [(&str, &[&str]); 5] = [
    (
        "DOCMANAGER",
        &[
            ":VLR-DOCUMENTCREATED",
            ":VLR-DOCUMENTBECAMECURRENT",
            ":VLR-DOCUMENTTOBEDESTROYED",
        ],
    ),
    (
        "COMMAND",
        &[
            ":VLR-COMMANDWILLSTART",
            ":VLR-COMMANDENDED",
            ":VLR-COMMANDCANCELLED",
            ":VLR-COMMANDFAILED",
        ],
    ),
    (
        "LISP",
        &[":VLR-LISPWILLSTART", ":VLR-LISPENDED", ":VLR-LISPCANCELLED"],
    ),
    (
        "MISCELLANEOUS",
        &[":VLR-PICKFIRSTMODIFIED", ":VLR-LAYOUTSWITCHED"],
    ),
    ("OBJECT", &[":VLR-MODIFIED", ":VLR-ERASED"]),
];

/// Common events this host does not send yet. Their names still evaluate to
/// themselves, so routines that register them load and run.
const QUIET_EVENTS: [&str; 15] = [
    ":VLR-UNKNOWNCOMMAND",
    ":VLR-SYSVARWILLCHANGE",
    ":VLR-SYSVARCHANGED",
    ":VLR-BEGINSAVE",
    ":VLR-SAVECOMPLETE",
    ":VLR-BEGINCLOSE",
    ":VLR-DOCUMENTTOBEACTIVATED",
    ":VLR-OBJECTAPPENDED",
    ":VLR-OBJECTMODIFIED",
    ":VLR-OBJECTERASED",
    ":VLR-COPIED",
    ":VLR-UNERASED",
    ":VLR-OPENEDFORMODIFY",
    ":VLR-MODIFYUNDONE",
    ":VLR-GOODBYE",
];

struct Reactor {
    scope: u64,
    kind: &'static str,
    data: Value,
    /// (event as an upper-case keyword, callback)
    reactions: Vec<(String, Value)>,
    owners: Vec<Value>,
    added: bool,
    notification: &'static str,
}

/// Set once any reactor was made: until then the host need not send events at all.
static IN_USE: AtomicBool = AtomicBool::new(false);

/// Whether any reactor was made in this process. Cheap; any thread.
pub fn in_use() -> bool {
    IN_USE.load(Ordering::Relaxed)
}

thread_local! {
    static REACTORS: RefCell<BTreeMap<u64, Reactor>> = const { RefCell::new(BTreeMap::new()) };
    static NEXT: Cell<u64> = const { Cell::new(1) };
    static SCOPE: Cell<u64> = const { Cell::new(0) };
    /// The event whose callbacks run now; `None` outside a callback.
    static CURRENT: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The document the next calls work in.
pub fn set_scope(scope: u64) {
    SCOPE.with(|s| s.set(scope));
}

/// Drops the reactors of a closed document.
pub fn drop_scope(scope: u64) {
    REACTORS.with(|r| r.borrow_mut().retain(|_, reactor| reactor.scope != scope));
}

pub fn is_reactor(handle: u64) -> bool {
    crate::handle_space::is_kind(handle, REACTOR_PREFIX)
}

/// Whether some added reactor of this scope waits for `event`: the host can skip
/// building the event's data when none does.
pub fn wants(event: &str) -> bool {
    let event = event.to_ascii_uppercase();
    let scope = SCOPE.with(Cell::get);
    REACTORS.with(|r| {
        r.borrow()
            .values()
            .any(|x| {
                x.added
                    && (x.scope == scope
                        || (x.kind != "OBJECT" && x.notification == "ALL-DOCUMENTS"))
                    && x.reactions.iter().any(|(e, _)| *e == event)
            })
    })
}

/// Runs the callbacks of every added non-object reactor that has `event`, as
/// `(callback reactor data)`. Gives the messages of the callbacks that failed;
/// a failing callback does not stop the others. Nothing runs while a callback is
/// already running: a callback's own commands do not call it again.
pub fn fire_editor(env: &mut Rc<RefCell<Env>>, event: &str, data: Value) -> Vec<String> {
    let event = event.to_ascii_uppercase();
    let calls = matching(&event, |r| r.kind != "OBJECT");
    // A command callback always gets (reactor (list "NAME")), as in other CAD programs: "" when the
    // name is unknown, never nil.
    let data = match data {
        Value::Nil if event.starts_with(":VLR-COMMAND") => Value::from_slice(&[Value::Str(String::new())]),
        other => other,
    };
    run(
        env,
        &event,
        calls
            .into_iter()
            .map(|(id, f)| (f, vec![Value::VlaObject(id), data.clone()])),
    )
}

/// Runs the callbacks for `event` of every added object reactor that has `owner`
/// among its owners, as `(callback owner reactor params)`.
pub fn fire_object(
    env: &mut Rc<RefCell<Env>>,
    owner: u64,
    event: &str,
    params: Value,
) -> Vec<String> {
    let event = event.to_ascii_uppercase();
    let owned =
        |r: &Reactor| r.kind == "OBJECT" && r.owners.iter().any(|o| owner_handle(o) == Some(owner));
    let calls = matching(&event, owned);
    run(
        env,
        &event,
        calls.into_iter().map(|(id, f)| {
            (
                f,
                vec![
                    Value::VlaObject(owner),
                    Value::VlaObject(id),
                    params.clone(),
                ],
            )
        }),
    )
}

/// The owners of this scope's added object reactors that wait for `event`.
pub fn watched_owners(event: &str) -> Vec<u64> {
    let event = event.to_ascii_uppercase();
    let scope = SCOPE.with(Cell::get);
    let mut owners: Vec<u64> = REACTORS.with(|r| {
        r.borrow()
            .values()
            .filter(|x| {
                x.added
                    && x.scope == scope
                    && x.kind == "OBJECT"
                    && x.reactions.iter().any(|(e, _)| *e == event)
            })
            .flat_map(|x| x.owners.iter().filter_map(owner_handle).collect::<Vec<_>>())
            .collect()
    });
    owners.sort_unstable();
    owners.dedup();
    owners
}

fn owner_handle(v: &Value) -> Option<u64> {
    match v {
        Value::VlaObject(h) | Value::Ename(h) => Some(*h),
        _ => None,
    }
}

fn matching(event: &str, keep: impl Fn(&Reactor) -> bool) -> Vec<(u64, Value)> {
    if CURRENT.with(|c| c.borrow().is_some()) {
        return Vec::new();
    }
    let scope = SCOPE.with(Cell::get);
    REACTORS.with(|r| {
        r.borrow()
            .iter()
            .filter(|(_, x)| {
                x.added
                    && (x.scope == scope
                        || (x.kind != "OBJECT" && x.notification == "ALL-DOCUMENTS"))
                    && keep(x)
            })
            .flat_map(|(id, x)| {
                x.reactions
                    .iter()
                    .filter(|(e, _)| e == event)
                    .map(|(_, f)| (*id, f.clone()))
            })
            .collect()
    })
}

struct CurrentEventGuard;

impl Drop for CurrentEventGuard {
    fn drop(&mut self) {
        CURRENT.with(|c| *c.borrow_mut() = None);
    }
}

fn run(
    env: &mut Rc<RefCell<Env>>,
    event: &str,
    calls: impl Iterator<Item = (Value, Vec<Value>)>,
) -> Vec<String> {
    let mut errors = Vec::new();
    for (callback, args) in calls {
        CURRENT.with(|c| *c.borrow_mut() = Some(event.to_string()));
        let result = {
            let _guard = CurrentEventGuard;
            call(env, &callback, &args)
        };
        match result {
            Ok(_) => {}
            Err(LispError::ExitWithValue) => {
                let _ = lisp_core::error::take_exit_value();
                lisp_core::error::clear_unwind_state();
            }
            Err(e) => {
                errors.push(format!("reactor callback for {event}: {e}"));
            }
        }
    }
    errors
}

fn call(env: &mut Rc<RefCell<Env>>, callback: &Value, args: &[Value]) -> Result<Value, LispError> {
    let f = match callback {
        Value::Sym(sym) => {
            let found = env.borrow().get(sym);
            found.ok_or_else(|| LispError::Eval(format!("no function {sym}")))?
        }
        other => other.clone(),
    };
    lisp_core::eval::apply(&f, args, env)
}

fn kind_of(name: &str) -> Option<&'static str> {
    let name = name.trim_start_matches(':').to_ascii_uppercase();
    let core = name.strip_prefix("VLR-")?.strip_suffix("-REACTOR")?;
    KINDS.iter().copied().find(|k| *k == core)
}

fn type_symbol(kind: &str) -> Value {
    Value::Sym(Symbol::new(&format!(":VLR-{kind}-REACTOR")))
}

fn reactor_id(v: &Value) -> Result<u64, LispError> {
    match v {
        Value::VlaObject(h) if is_reactor(*h) && REACTORS.with(|r| r.borrow().contains_key(h)) => {
            Ok(*h)
        }
        other => Err(LispError::TypeError {
            expected: "reactor",
            actual: other.to_string(),
        }),
    }
}

fn with_reactor<T>(v: &Value, f: impl FnOnce(&mut Reactor) -> T) -> Result<T, LispError> {
    let id = reactor_id(v)?;
    Ok(REACTORS.with(|r| f(r.borrow_mut().get_mut(&id).expect("checked"))))
}

fn reactions(list: &Value) -> Result<Vec<(String, Value)>, LispError> {
    let items = if list.is_nil() {
        Vec::new()
    } else {
        list.to_vec().ok_or_else(|| LispError::TypeError {
            expected: "list of (event . callback) pairs",
            actual: list.to_string(),
        })?
    };
    items
        .into_iter()
        .map(|pair| match (pair.car(), pair.cdr()) {
            (Value::Sym(event), callback) if matches!(pair, Value::Cons(_)) => {
                Ok((event.as_str().to_ascii_uppercase(), callback))
            }
            _ => Err(LispError::TypeError {
                expected: "(event . callback) pair",
                actual: pair.to_string(),
            }),
        })
        .collect()
}

fn count(args: &[Value], min: usize, max: usize, expected: &'static str) -> Result<(), LispError> {
    if (min..=max).contains(&args.len()) {
        Ok(())
    } else {
        Err(LispError::WrongArgCount {
            expected,
            actual: args.len(),
        })
    }
}

fn make(
    kind: &'static str,
    owners: Vec<Value>,
    data: Value,
    callbacks: &Value,
) -> Result<Value, LispError> {
    let reactions = reactions(callbacks)?;
    let id = REACTOR_PREFIX | NEXT.with(|n| n.replace(n.get() + 1));
    let scope = SCOPE.with(Cell::get);
    IN_USE.store(true, Ordering::Relaxed);
    REACTORS.with(|r| {
        r.borrow_mut().insert(
            id,
            Reactor {
                scope,
                kind,
                data,
                reactions,
                owners,
                added: true,
                notification: "ACTIVE-DOCUMENT-ONLY",
            },
        )
    });
    Ok(Value::VlaObject(id))
}

pub fn register(env: &mut Env) {
    // Type and event names evaluate to themselves, as routines pass them unquoted.
    let types = KINDS.map(|k| format!(":VLR-{k}-REACTOR"));
    let events = EVENTS
        .iter()
        .flat_map(|(_, e)| e.iter())
        .chain(QUIET_EVENTS.iter());
    for name in types
        .iter()
        .map(String::as_str)
        .chain(events.copied())
        .chain([":ACTIVE-DOCUMENT-ONLY", ":ALL-DOCUMENTS"])
    {
        let sym = Symbol::new(name);
        env.set_local(sym, Value::Sym(sym));
    }
    const KIND_SUBRS: [(&str, &str); 19] = [
        ("ACDB", "VLR-ACDB-REACTOR"),
        ("COMMAND", "VLR-COMMAND-REACTOR"),
        ("DEEPCLONE", "VLR-DEEPCLONE-REACTOR"),
        ("DOCMANAGER", "VLR-DOCMANAGER-REACTOR"),
        ("DWG", "VLR-DWG-REACTOR"),
        ("DXF", "VLR-DXF-REACTOR"),
        ("EDITOR", "VLR-EDITOR-REACTOR"),
        ("INSERT", "VLR-INSERT-REACTOR"),
        ("LINKER", "VLR-LINKER-REACTOR"),
        ("LISP", "VLR-LISP-REACTOR"),
        ("MISCELLANEOUS", "VLR-MISCELLANEOUS-REACTOR"),
        ("MOUSE", "VLR-MOUSE-REACTOR"),
        ("OBJECT", "VLR-OBJECT-REACTOR"),
        ("SYSVAR", "VLR-SYSVAR-REACTOR"),
        ("TOOLBAR", "VLR-TOOLBAR-REACTOR"),
        ("UNDO", "VLR-UNDO-REACTOR"),
        ("WBLOCK", "VLR-WBLOCK-REACTOR"),
        ("WINDOW", "VLR-WINDOW-REACTOR"),
        ("XREF", "VLR-XREF-REACTOR"),
    ];
    for &(kind, name) in &KIND_SUBRS {
        if kind == "OBJECT" {
            // (vlr-object-reactor owners data callbacks)
            env.def_subr(name, move |args, _| {
                count(args, 3, 3, "3 (owners data callbacks)")?;
                let owners = if args[0].is_nil() {
                    Vec::new()
                } else {
                    args[0].to_vec().ok_or_else(|| LispError::TypeError {
                        expected: "list of VLA-object owners",
                        actual: args[0].to_string(),
                    })?
                };
                if let Some(bad) = owners.iter().find(|o| owner_handle(o).is_none()) {
                    return Err(LispError::TypeError {
                        expected: "VLA-object owner",
                        actual: bad.to_string(),
                    });
                }
                make(kind, owners, args[1].clone(), &args[2])
            });
        } else {
            // (vlr-command-reactor data callbacks) and the other editor-type reactors
            env.def_subr(name, move |args, _| {
                count(args, 2, 2, "2 (data callbacks)")?;
                make(kind, Vec::new(), args[0].clone(), &args[1])
            });
        }
    }

    env.def_subr("VLR-ADD", |args, _| {
        count(args, 1, 1, "1 (reactor)")?;
        with_reactor(&args[0], |r| r.added = true)?;
        Ok(args[0].clone())
    });
    env.def_subr("VLR-REMOVE", |args, _| {
        count(args, 1, 1, "1 (reactor)")?;
        with_reactor(&args[0], |r| r.added = false)?;
        Ok(args[0].clone())
    });
    env.def_subr("VLR-ADDED-P", |args, _| {
        count(args, 1, 1, "1 (reactor)")?;
        Ok(if with_reactor(&args[0], |r| r.added)? {
            Value::T
        } else {
            Value::Nil
        })
    });
    env.def_subr("VLR-REMOVE-ALL", |args, _| {
        count(args, 0, 1, "0 or 1 (reactor-type)")?;
        let only = match args.first() {
            Some(Value::Sym(s)) => Some(kind_of(s.as_str()).ok_or_else(|| bad_type(&args[0]))?),
            Some(other) => return Err(bad_type(other)),
            None => None,
        };
        let scope = SCOPE.with(Cell::get);
        REACTORS.with(|r| {
            for x in r
                .borrow_mut()
                .values_mut()
                .filter(|x| x.scope == scope && only.map_or(true, |k| k == x.kind))
            {
                x.added = false;
            }
        });
        Ok(Value::Nil)
    });
    // (vlr-reactors [type ...]): ((:VLR-Command-Reactor r1 r2) ...), removed reactors too.
    env.def_subr("VLR-REACTORS", |args, _| {
        let mut kinds = Vec::new();
        for a in args {
            match a {
                Value::Sym(s) => kinds.push(kind_of(s.as_str()).ok_or_else(|| bad_type(a))?),
                other => return Err(bad_type(other)),
            }
        }
        let scope = SCOPE.with(Cell::get);
        let groups: Vec<Value> = KINDS
            .iter()
            .filter(|k| kinds.is_empty() || kinds.contains(k))
            .filter_map(|k| {
                let ids: Vec<Value> = REACTORS.with(|r| {
                    r.borrow()
                        .iter()
                        .filter(|(_, x)| x.scope == scope && x.kind == *k)
                        .map(|(id, _)| Value::VlaObject(*id))
                        .collect()
                });
                (!ids.is_empty()).then(|| Value::cons(type_symbol(k), Value::from_slice(&ids)))
            })
            .collect();
        Ok(Value::from_slice(&groups))
    });
    env.def_subr("VLR-DATA", |args, _| {
        count(args, 1, 1, "1 (reactor)")?;
        with_reactor(&args[0], |r| r.data.clone())
    });
    env.def_subr("VLR-DATA-SET", |args, _| {
        count(args, 2, 2, "2 (reactor data)")?;
        with_reactor(&args[0], |r| r.data = args[1].clone())?;
        Ok(args[1].clone())
    });
    env.def_subr("VLR-BEEP-REACTION", |_args, _| {
        lisp_core::write_output("\x07");
        Ok(Value::Nil)
    });
    env.def_subr("VLR-TRACE-REACTION", |args, _| {
        let joined: Vec<String> = args.iter().map(|v| v.to_string()).collect();
        lisp_core::write_output(&format!("; vlr-trace-reaction: {}\n", joined.join(" ")));
        Ok(Value::Nil)
    });
    env.def_subr("VLR-NOTIFICATION", |args, _| {
        count(args, 1, 1, "1 (reactor)")?;
        with_reactor(&args[0], |r| Value::Sym(Symbol::new(r.notification)))
    });
    env.def_subr("VLR-SET-NOTIFICATION", |args, _| {
        count(args, 2, 2, "2 (reactor range)")?;
        let range: &'static str = match &args[1] {
            Value::Sym(s) => match s.as_str().trim_start_matches(':').to_ascii_uppercase().as_str() {
                "ACTIVE-DOCUMENT-ONLY" => "ACTIVE-DOCUMENT-ONLY",
                "ALL-DOCUMENTS" => "ALL-DOCUMENTS",
                _ => {
                    return Err(LispError::TypeError {
                        expected: "'active-document-only or 'all-documents",
                        actual: args[1].to_string(),
                    })
                }
            },
            other => {
                return Err(LispError::TypeError {
                    expected: "'active-document-only or 'all-documents",
                    actual: other.to_string(),
                })
            }
        };
        with_reactor(&args[0], |r| r.notification = range)?;
        Ok(args[0].clone())
    });
    env.def_subr("VLR-TYPE", |args, _| {
        count(args, 1, 1, "1 (reactor)")?;
        with_reactor(&args[0], |r| type_symbol(r.kind))
    });
    env.def_subr("VLR-TYPES", |args, _| {
        count(args, 0, 0, "0")?;
        Ok(Value::from_slice(&KINDS.map(type_symbol)))
    });
    env.def_subr("VLR-REACTION-NAMES", |args, _| {
        count(args, 1, 1, "1 (reactor-type)")?;
        let kind = match &args[0] {
            Value::Sym(s) => kind_of(s.as_str()).ok_or_else(|| bad_type(&args[0]))?,
            other => return Err(bad_type(other)),
        };
        let names = EVENTS
            .iter()
            .find(|(k, _)| *k == kind)
            .map_or(&[][..], |(_, e)| *e);
        Ok(Value::from_slice(
            &names
                .iter()
                .map(|n| Value::Sym(Symbol::new(n)))
                .collect::<Vec<_>>(),
        ))
    });
    env.def_subr("VLR-REACTIONS", |args, _| {
        count(args, 1, 1, "1 (reactor)")?;
        with_reactor(&args[0], |r| {
            let pairs: Vec<Value> = r
                .reactions
                .iter()
                .map(|(e, f)| Value::cons(Value::Sym(Symbol::new(e)), f.clone()))
                .collect();
            Value::from_slice(&pairs)
        })
    });
    // (vlr-reaction-set reactor event callback)
    env.def_subr("VLR-REACTION-SET", |args, _| {
        count(args, 3, 3, "3 (reactor event callback)")?;
        let Value::Sym(event) = &args[1] else {
            return Err(LispError::TypeError {
                expected: "event symbol",
                actual: args[1].to_string(),
            });
        };
        let event = event.as_str().to_ascii_uppercase();
        with_reactor(&args[0], |r| {
            r.reactions.retain(|(e, _)| *e != event);
            r.reactions.push((event, args[2].clone()));
        })?;
        Ok(args[2].clone())
    });
    env.def_subr("VLR-OWNERS", |args, _| {
        count(args, 1, 1, "1 (reactor)")?;
        with_reactor(&args[0], |r| Value::from_slice(&r.owners))
    });
    env.def_subr("VLR-OWNER-ADD", |args, _| {
        count(args, 2, 2, "2 (reactor owner)")?;
        let Some(h) = owner_handle(&args[1]) else {
            return Err(LispError::TypeError {
                expected: "VLA-object owner",
                actual: args[1].to_string(),
            });
        };
        with_reactor(&args[0], |r| {
            if !r.owners.iter().any(|o| owner_handle(o) == Some(h)) {
                r.owners.push(args[1].clone());
            }
        })?;
        Ok(args[1].clone())
    });
    env.def_subr("VLR-OWNER-REMOVE", |args, _| {
        count(args, 2, 2, "2 (reactor owner)")?;
        let Some(h) = owner_handle(&args[1]) else {
            return Err(LispError::TypeError {
                expected: "VLA-object owner",
                actual: args[1].to_string(),
            });
        };
        with_reactor(&args[0], |r| r.owners.retain(|o| owner_handle(o) != Some(h)))?;
        Ok(args[1].clone())
    });
    env.def_subr("VLR-CURRENT-REACTION-NAME", |args, _| {
        count(args, 0, 0, "0")?;
        Ok(CURRENT.with(|c| {
            c.borrow()
                .as_ref()
                .map_or(Value::Nil, |e| Value::Sym(Symbol::new(e)))
        }))
    });
    // Reactors are not saved with the drawing here: making one persistent fails (nil).
    env.def_subr("VLR-PERS", |args, _| {
        count(args, 1, 1, "1 (reactor)")?;
        reactor_id(&args[0])?;
        Ok(Value::Nil)
    });
    env.def_subr("VLR-PERS-P", |args, _| {
        count(args, 1, 1, "1 (reactor)")?;
        reactor_id(&args[0])?;
        Ok(Value::Nil)
    });
    env.def_subr("VLR-PERS-RELEASE", |args, _| {
        count(args, 1, 1, "1 (reactor)")?;
        reactor_id(&args[0])?;
        Ok(args[0].clone())
    });
    env.def_subr("VLR-PERS-LIST", |args, _| {
        count(args, 0, 1, "0 or 1 ([reactor])")?;
        if let Some(arg) = args.first() {
            if !arg.is_nil() {
                reactor_id(arg)?;
            }
        }
        Ok(Value::Nil)
    });
}

fn bad_type(v: &Value) -> LispError {
    LispError::TypeError {
        expected: "reactor type such as :VLR-Command-Reactor",
        actual: v.to_string(),
    }
}
