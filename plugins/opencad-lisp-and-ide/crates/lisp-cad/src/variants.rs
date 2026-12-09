//! Variants and safearrays: the typed values ActiveX calls take and return.
//!
//! A variant is a value with a type code; a safearray has an element type, bounds per
//! dimension and elements that change in place. ActiveX calls take them unwrapped
//! ([`com_plain`]), so a script may pass a variant, a safearray or a plain list.

use std::cell::RefCell;
use std::rc::Rc;

use lisp_core::{variant_number_text, Env, LispError, SafeArray, Symbol, Value, Variant};

const VB_EMPTY: i64 = 0;
const VB_NULL: i64 = 1;
const VB_INTEGER: i64 = 2;
const VB_LONG: i64 = 3;
const VB_SINGLE: i64 = 4;
const VB_DOUBLE: i64 = 5;
const VB_STRING: i64 = 8;
const VB_OBJECT: i64 = 9;
const VB_BOOLEAN: i64 = 11;
const VB_VARIANT: i64 = 12;
const VB_ARRAY: i64 = 8192;

const MAX_NESTING_DEPTH: usize = 64;

/// The value an ActiveX call works with: variants unwrapped, safearrays as (nested) lists.
pub fn com_plain(v: &Value) -> Value {
    fn needs(v: &Value, depth: usize) -> bool {
        if depth >= MAX_NESTING_DEPTH {
            return false;
        }
        match v {
            Value::Variant(_) | Value::SafeArray(_) => true,
            Value::Cons(c) => needs(&c.car, depth + 1) || needs(&c.cdr, depth + 1),
            _ => false,
        }
    }
    fn inner(v: &Value, depth: usize) -> Value {
        if depth >= MAX_NESTING_DEPTH {
            return v.clone();
        }
        match v {
            Value::Variant(x) => inner(&x.value, depth + 1),
            Value::SafeArray(a) => inner(&a.to_list(), depth + 1),
            Value::Cons(c) if needs(v, depth) => {
                Value::cons(inner(&c.car, depth + 1), inner(&c.cdr, depth + 1))
            }
            _ => v.clone(),
        }
    }
    inner(v, 0)
}

/// A variant holding an array, as ActiveX returns one: doubles, strings, objects or variants.
pub fn array_variant(items: Vec<Value>) -> Value {
    let vt = if items.iter().all(|v| matches!(v, Value::Int(_) | Value::Real(_))) {
        VB_DOUBLE
    } else if items.iter().all(|v| matches!(v, Value::Str(_))) {
        VB_STRING
    } else if items.iter().all(|v| matches!(v, Value::VlaObject(_))) {
        VB_OBJECT
    } else {
        VB_VARIANT
    };
    let items = items.iter().map(|v| store(v, vt).unwrap_or_else(|_| v.clone())).collect();
    variant(VB_ARRAY + vt, SafeArray::from_items(vt, items))
}

fn variant(vt: i64, value: Value) -> Value {
    Value::Variant(Rc::new(Variant { vt, value }))
}

fn is_true(v: &Value) -> bool {
    matches!(v, Value::Sym(s) if s.as_str() == ":VLAX-TRUE")
}

fn is_false(v: &Value) -> bool {
    matches!(v, Value::Sym(s) if s.as_str() == ":VLAX-FALSE")
}

fn boolean(b: bool) -> Value {
    Value::Sym(Symbol::new(if b { ":VLAX-TRUE" } else { ":VLAX-FALSE" }))
}

fn no_coercion(v: &Value) -> LispError {
    LispError::Eval(format!("lisp value has no coercion to VARIANT with this type:  {v}"))
}

fn bad_type(test: &str, v: &Value) -> LispError {
    LispError::Eval(format!("bad argument type: {test} {v}"))
}

fn fixnum(v: &Value) -> Result<i64, LispError> {
    match v {
        Value::Int(n) => Ok(*n),
        other => Err(LispError::Eval(format!("bad argument type: fixnump: {other}"))),
    }
}

fn invalid_index() -> LispError {
    LispError::Eval("ActiveX Server returned an error: Invalid index".to_string())
}

/// The type a value gets in a variant without an explicit type, or None when it has none.
fn natural(v: &Value) -> Option<Variant> {
    let vt = match v {
        Value::Variant(x) => return Some((**x).clone()),
        Value::SafeArray(a) => VB_ARRAY + a.vt,
        Value::Nil => VB_EMPTY,
        Value::Int(_) => VB_LONG,
        Value::Real(_) => VB_DOUBLE,
        Value::Str(_) => VB_STRING,
        Value::VlaObject(_) => VB_OBJECT,
        Value::T => return Some(Variant { vt: VB_BOOLEAN, value: boolean(true) }),
        v if is_true(v) || is_false(v) => VB_BOOLEAN,
        _ => return None,
    };
    Some(Variant { vt, value: v.clone() })
}

/// `v` converted to the scalar type `vt`, or None when it does not convert. Booleans count as
/// -1 / 0, nil as 0 or "", and whole numbers round half to even.
fn convert(v: &Value, vt: i64) -> Option<Value> {
    let number = || -> Option<f64> {
        match v {
            Value::Int(n) => Some(*n as f64),
            Value::Real(r) => Some(*r),
            Value::Str(s) => s.trim().parse::<f64>().ok().filter(|r| r.is_finite()),
            Value::Nil => Some(0.0),
            Value::T => Some(-1.0),
            v if is_true(v) => Some(-1.0),
            v if is_false(v) => Some(0.0),
            _ => None,
        }
    };
    let whole = |lo: f64, hi: f64| {
        let r = number()?.round_ties_even();
        (lo..=hi).contains(&r).then_some(Value::Int(r as i64))
    };
    match vt {
        VB_EMPTY | VB_NULL => Some(Value::Nil),
        VB_INTEGER => whole(i16::MIN as f64, i16::MAX as f64),
        VB_LONG => whole(i32::MIN as f64, i32::MAX as f64),
        VB_SINGLE | VB_DOUBLE => number().map(Value::Real),
        VB_STRING => match v {
            Value::Str(s) => Some(Value::Str(s.clone())),
            Value::Int(n) => Some(Value::Str(n.to_string())),
            Value::Real(r) => Some(Value::Str(variant_number_text(*r))),
            Value::Nil => Some(Value::Str(String::new())),
            _ => number().map(|n| Value::Str(variant_number_text(n))),
        },
        VB_BOOLEAN => match v {
            Value::Str(s) if s.trim().eq_ignore_ascii_case("true") => Some(boolean(true)),
            Value::Str(s) if s.trim().eq_ignore_ascii_case("false") => Some(boolean(false)),
            _ => number().map(|n| boolean(n != 0.0)),
        },
        VB_OBJECT => matches!(v, Value::VlaObject(_)).then(|| v.clone()),
        _ => None,
    }
}

/// `v` as an element of a safearray of type `vt`.
fn store(v: &Value, vt: i64) -> Result<Value, LispError> {
    let plain = match v {
        Value::Variant(x) if vt != VB_VARIANT => &x.value,
        _ => v,
    };
    match vt {
        VB_VARIANT => natural(v).map(|x| Value::Variant(Rc::new(x))).ok_or_else(|| no_coercion(v)),
        VB_OBJECT if plain.is_nil() => Ok(Value::Nil),
        VB_INTEGER | VB_LONG | VB_SINGLE | VB_DOUBLE | VB_STRING | VB_BOOLEAN | VB_OBJECT => {
            convert(plain, vt).ok_or_else(|| no_coercion(v))
        }
        _ => Ok(plain.clone()),
    }
}

fn empty_element(vt: i64) -> Value {
    match vt {
        VB_INTEGER | VB_LONG => Value::Int(0),
        VB_SINGLE | VB_DOUBLE => Value::Real(0.0),
        VB_STRING => Value::Str(String::new()),
        VB_BOOLEAN => boolean(false),
        VB_VARIANT => variant(VB_EMPTY, Value::Nil),
        _ => Value::Nil,
    }
}

fn safearray_arg<'a>(v: &'a Value) -> Result<&'a Rc<SafeArray>, LispError> {
    match v {
        Value::SafeArray(a) => Ok(a),
        other => Err(bad_type("safearrayp", other)),
    }
}

fn arity(args: &[Value], min: usize, max: usize) -> Result<(), LispError> {
    if args.len() < min {
        return Err(LispError::Eval("too few arguments".to_string()));
    }
    if args.len() > max {
        return Err(LispError::Eval("too many arguments".to_string()));
    }
    Ok(())
}

fn dim_len(lo: i64, hi: i64) -> Option<usize> {
    usize::try_from(i128::from(hi) - i128::from(lo) + 1).ok()
}

fn contains_safearray(v: &Value, target: &Rc<SafeArray>, depth: usize) -> bool {
    if depth >= MAX_NESTING_DEPTH {
        return true;
    }
    match v {
        Value::Variant(x) => contains_safearray(&x.value, target, depth + 1),
        Value::SafeArray(other) => {
            Rc::ptr_eq(other, target)
                || other
                    .items
                    .try_borrow()
                    .map_or(true, |items| {
                        items.iter().any(|item| contains_safearray(item, target, depth + 1))
                    })
        }
        Value::Cons(c) => {
            contains_safearray(&c.car, target, depth + 1)
                || contains_safearray(&c.cdr, target, depth + 1)
        }
        _ => false,
    }
}

fn cyclic_error() -> LispError {
    LispError::Eval("ActiveX Server returned an error: Cyclic safearray reference".to_string())
}

/// The position of the element at `indices` (one per dimension).
fn position(sa: &SafeArray, indices: &[Value]) -> Result<usize, LispError> {
    let mut pos = 0usize;
    for (index, (lo, hi)) in indices.iter().zip(&sa.bounds) {
        let i = fixnum(index)?;
        if i < *lo || i > *hi {
            return Err(invalid_index());
        }
        let len = dim_len(*lo, *hi).ok_or_else(invalid_index)?;
        let offset = usize::try_from(i128::from(i) - i128::from(*lo)).map_err(|_| invalid_index())?;
        pos = pos
            .checked_mul(len)
            .and_then(|p| p.checked_add(offset))
            .ok_or_else(invalid_index)?;
    }
    Ok(pos)
}

/// The elements of a fill list in row order, if its shape matches `sizes`.
fn fill_items(list: &Value, sizes: &[usize], out: &mut Vec<Value>) -> bool {
    let Some(items) = list.to_vec() else {
        return false;
    };
    match sizes {
        [] => false,
        [n] if items.len() == *n => {
            out.extend(items);
            true
        }
        [n, rest @ ..] if items.len() == *n && !rest.is_empty() => {
            items.iter().all(|row| fill_items(row, rest, out))
        }
        _ => false,
    }
}

/// The type code a value would have as a variant, for code that still gets lists from
/// ActiveX properties.
fn list_type(v: &Value) -> i64 {
    match v.to_vec() {
        Some(items) if items.iter().all(|v| matches!(v, Value::Real(_) | Value::Int(_))) => VB_ARRAY + VB_DOUBLE,
        Some(items) if items.iter().all(|v| matches!(v, Value::Str(_))) => VB_ARRAY + VB_STRING,
        _ => VB_ARRAY + VB_VARIANT,
    }
}

pub fn register(env: &mut Env) {
    env.def_subr("VLAX-MAKE-VARIANT", |args, _| {
        arity(args, 0, 2)?;
        let Some(value) = args.first() else {
            return Ok(variant(VB_EMPTY, Value::Nil));
        };
        let Some(vt) = args.get(1) else {
            return natural(value).map(|x| Value::Variant(Rc::new(x))).ok_or_else(|| no_coercion(value));
        };
        let vt = fixnum(vt)?;
        if vt == VB_VARIANT {
            return natural(value).map(|x| Value::Variant(Rc::new(x))).ok_or_else(|| no_coercion(value));
        }
        let plain = match value {
            Value::Variant(x) => &x.value,
            v => v,
        };
        if vt & VB_ARRAY != 0 {
            return match plain {
                Value::SafeArray(a) if VB_ARRAY + a.vt == vt => Ok(variant(vt, plain.clone())),
                _ => Err(no_coercion(value)),
            };
        }
        convert(plain, vt).map(|x| variant(vt, x)).ok_or_else(|| no_coercion(value))
    });

    // Lists pass through: some ActiveX properties still give a list where a variant is expected.
    env.def_subr("VLAX-VARIANT-VALUE", |args, _| {
        arity(args, 1, 1)?;
        match &args[0] {
            Value::Variant(x) => Ok(x.value.clone()),
            // ActiveX properties come back as plain values, so those pass through.
            other => Ok(other.clone()),
        }
    });

    // Kept for scripts written for OCS: the elements of a safearray as a list.
    env.def_subr("VLAX-SAFEARRAY-VALUE", |args, _| {
        arity(args, 1, 1)?;
        match &args[0] {
            Value::SafeArray(a) => Ok(a.to_list()),
            other => Ok(other.clone()),
        }
    });

    env.def_subr("VLAX-VARIANT-TYPE", |args, _| {
        arity(args, 1, 1)?;
        match &args[0] {
            Value::Variant(x) => Ok(Value::Int(x.vt)),
            // Plain values (what ActiveX properties give here) answer with the type they would get.
            v @ Value::Cons(_) => Ok(Value::Int(list_type(v))),
            other => natural(other).map(|x| Value::Int(x.vt)).ok_or_else(|| bad_type("variantp", other)),
        }
    });

    // nil when the value does not convert.
    env.def_subr("VLAX-VARIANT-CHANGE-TYPE", |args, _| {
        arity(args, 2, 2)?;
        let Value::Variant(x) = &args[0] else {
            return Err(bad_type("variantp", &args[0]));
        };
        let vt = fixnum(&args[1])?;
        if vt == VB_VARIANT || (vt | x.vt) & VB_ARRAY != 0 {
            return Ok(if vt == x.vt { args[0].clone() } else { Value::Nil });
        }
        Ok(convert(&x.value, vt).map_or(Value::Nil, |v| variant(vt, v)))
    });

    env.def_subr("VLAX-MAKE-SAFEARRAY", |args, _| {
        arity(args, 2, usize::MAX)?;
        let vt = fixnum(&args[0])?;
        let mut bounds = Vec::with_capacity(args.len() - 1);
        for bound in &args[1..] {
            let Value::Cons(c) = bound else {
                return Err(LispError::Eval("Array specification (bounds) is not a dotted pair.".to_string()));
            };
            if matches!(c.cdr, Value::Cons(_) | Value::Nil) {
                return Err(LispError::Eval("Array specification (bounds) is not a dotted pair.".to_string()));
            }
            let (lo, hi) = (fixnum(&c.car)?, fixnum(&c.cdr)?);
            if hi < lo {
                return Err(LispError::Eval(
                    "Upper bound in SAFEARRAYBOUND occurred to be less than lower.".to_string(),
                ));
            }
            bounds.push((lo, hi));
        }
        // A script runs inside the host: refuse an array too large to allocate instead of
        // aborting the whole program.
        let count = bounds
            .iter()
            .try_fold(1usize, |n, (lo, hi)| dim_len(*lo, *hi).and_then(|d| n.checked_mul(d)))
            .filter(|&n| n <= 1 << 24)
            .ok_or_else(|| LispError::Eval("ActiveX Server returned an error: Out of memory".to_string()))?;
        let items = vec![empty_element(vt); count];
        Ok(Value::SafeArray(Rc::new(SafeArray { vt, bounds, items: RefCell::new(items) })))
    });

    // The list must have the array's shape; elements are converted to the array's type.
    env.def_subr("VLAX-SAFEARRAY-FILL", |args, _| {
        arity(args, 2, 2)?;
        let sa = safearray_arg(&args[0])?;
        let Some(sizes) = sa
            .bounds
            .iter()
            .map(|(lo, hi)| dim_len(*lo, *hi))
            .collect::<Option<Vec<usize>>>()
        else {
            return Err(LispError::Eval(format!(
                "vlax-safearray-fill failed.  Invalid initialization list. {} {}",
                args[0], args[1]
            )));
        };
        let mut items = Vec::new();
        if !fill_items(&args[1], &sizes, &mut items) {
            return Err(LispError::Eval(format!(
                "vlax-safearray-fill failed.  Invalid initialization list. {} {}",
                args[0], args[1]
            )));
        }
        let mut converted = Vec::with_capacity(items.len());
        for item in &items {
            let value = store(item, sa.vt)?;
            if contains_safearray(&value, sa, 0) {
                return Err(cyclic_error());
            }
            converted.push(value);
        }
        *sa.items.borrow_mut() = converted;
        Ok(args[0].clone())
    });

    env.def_subr("VLAX-SAFEARRAY-PUT-ELEMENT", |args, _| {
        arity(args, 3, usize::MAX)?;
        let sa = safearray_arg(&args[0])?;
        let (value, indices) = args[1..].split_last().expect("three or more arguments");
        if indices.len() != sa.bounds.len() {
            return Err(LispError::Eval("Illegal count of array indices. ".to_string()));
        }
        let pos = position(sa, indices)?;
        let stored = store(value, sa.vt)?;
        if contains_safearray(&stored, sa, 0) {
            return Err(cyclic_error());
        }
        sa.items.borrow_mut()[pos] = stored;
        Ok(value.clone())
    });

    env.def_subr("VLAX-SAFEARRAY-GET-ELEMENT", |args, _| {
        arity(args, 2, usize::MAX)?;
        let sa = safearray_arg(&args[0])?;
        let indices = &args[1..];
        if indices.len() != sa.bounds.len() {
            return Err(LispError::Eval(format!(
                "safearray-get-element failed. Wrong count of indexes: {}",
                indices.len()
            )));
        }
        let pos = position(sa, indices)?;
        let item = sa.items.borrow()[pos].clone();
        Ok(item)
    });

    for (name, upper) in [("VLAX-SAFEARRAY-GET-L-BOUND", false), ("VLAX-SAFEARRAY-GET-U-BOUND", true)] {
        env.def_subr(name, move |args, _| {
            arity(args, 2, 2)?;
            let sa = safearray_arg(&args[0])?;
            let dim = fixnum(&args[1])?;
            let (lo, hi) = dim
                .checked_sub(1)
                .and_then(|d| usize::try_from(d).ok())
                .and_then(|d| sa.bounds.get(d))
                .ok_or_else(invalid_index)?;
            Ok(Value::Int(if upper { *hi } else { *lo }))
        });
    }

    env.def_subr("VLAX-SAFEARRAY-GET-DIM", |args, _| {
        arity(args, 1, 1)?;
        Ok(Value::Int(safearray_arg(&args[0])?.bounds.len() as i64))
    });

    env.def_subr("VLAX-SAFEARRAY-TYPE", |args, _| {
        arity(args, 1, 1)?;
        Ok(Value::Int(safearray_arg(&args[0])?.vt))
    });

    // Lists pass through, as for vlax-variant-value.
    env.def_subr("VLAX-SAFEARRAY->LIST", |args, _| {
        arity(args, 1, 1)?;
        match &args[0] {
            Value::SafeArray(a) => Ok(a.to_list()),
            v @ (Value::Cons(_) | Value::Nil) => Ok(v.clone()),
            other => Err(bad_type("safearrayp", other)),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_text_matches_the_reference() {
        for (x, want) in [(5.0, "5"), (2.5, "2.5"), (0.1, "0.1"), (1e20, "1E+20"), (123456789.0, "123456789"), (0.0001, "0.0001"), (0.00001, "1E-05"), (-1.5, "-1.5")] {
            assert_eq!(variant_number_text(x), want, "{x}");
        }
    }

    #[test]
    fn com_plain_unwraps_nested_values() {
        let sa = SafeArray::from_items(VB_DOUBLE, vec![Value::Real(1.0), Value::Real(2.0)]);
        let v = variant(VB_ARRAY + VB_DOUBLE, sa);
        assert_eq!(com_plain(&v).to_string(), "(1.0 2.0)");
        let list = Value::from_slice(&[Value::Int(1), v]);
        assert_eq!(com_plain(&list).to_string(), "(1 (1.0 2.0))");
    }

    #[test]
    fn i64_extreme_bounds_and_dim_indices_do_not_overflow() {
        let mut env = lisp_core::create_default_env();
        register(&mut env.borrow_mut());

        let make_fn = env.borrow().get(&Symbol::new("VLAX-MAKE-SAFEARRAY")).unwrap();
        let err = lisp_core::eval::apply(
            &make_fn,
            &[
                Value::Int(VB_DOUBLE),
                Value::cons(Value::Int(0), Value::Int(i64::MAX)),
            ],
            &mut env,
        )
        .unwrap_err();
        assert!(err.to_string().contains("Out of memory"), "{err}");

        let err2 = lisp_core::eval::apply(
            &make_fn,
            &[
                Value::Int(VB_DOUBLE),
                Value::cons(Value::Int(-1), Value::Int(i64::MAX)),
            ],
            &mut env,
        )
        .unwrap_err();
        assert!(err2.to_string().contains("Out of memory"), "{err2}");

        let err3 = lisp_core::eval::apply(
            &make_fn,
            &[
                Value::Int(VB_DOUBLE),
                Value::cons(Value::Int(i64::MIN), Value::Int(i64::MAX)),
            ],
            &mut env,
        )
        .unwrap_err();
        assert!(err3.to_string().contains("Out of memory"), "{err3}");

        let sa = lisp_core::eval::apply(
            &make_fn,
            &[
                Value::Int(VB_DOUBLE),
                Value::cons(Value::Int(0), Value::Int(1)),
            ],
            &mut env,
        )
        .unwrap();
        let lbound_fn = env.borrow().get(&Symbol::new("VLAX-SAFEARRAY-GET-L-BOUND")).unwrap();
        let err_min = lisp_core::eval::apply(&lbound_fn, &[sa, Value::Int(i64::MIN)], &mut env)
            .unwrap_err();
        assert!(err_min.to_string().contains("Invalid index"), "{err_min}");
    }
}
