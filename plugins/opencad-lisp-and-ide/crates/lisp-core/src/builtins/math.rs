use crate::ast::Value;
use crate::env::Env;
use crate::error::LispError;

pub fn register(env: &mut Env) {
    env.def_subr("+", |args, _| {
        let mut is_real = false;
        let mut sum_int = 0i64;
        let mut sum_real = 0.0f64;

        for arg in args {
            match arg {
                Value::Int(n) => {
                    if is_real {
                        sum_real += *n as f64;
                    } else {
                        sum_int = wrap32(sum_int.wrapping_add(*n));
                    }
                }
                Value::Real(r) => {
                    if !is_real {
                        is_real = true;
                        sum_real = (sum_int as f64) + r;
                    } else {
                        sum_real += r;
                    }
                }
                other => return Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
            }
        }

        if is_real { Ok(Value::Real(sum_real)) } else { Ok(Value::Int(wrap32(sum_int))) }
    });

    env.def_subr("-", |args, _| {
        if args.is_empty() {
            return Ok(Value::Int(0));
        }
        if args.len() == 1 {
            return match &args[0] {
                Value::Int(n) => Ok(Value::Int(wrap32(n.wrapping_neg()))),
                Value::Real(r) => Ok(Value::Real(-r)),
                other => Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
            };
        }

        let mut is_real = false;
        let mut acc_int = match &args[0] {
            Value::Int(n) => wrap32(*n),
            Value::Real(_r) => { is_real = true; 0 },
            other => return Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
        };
        let mut acc_real = match &args[0] {
            Value::Real(r) => *r,
            _ => 0.0,
        };

        for arg in &args[1..] {
            match arg {
                Value::Int(n) => {
                    if is_real {
                        acc_real -= *n as f64;
                    } else {
                        acc_int = wrap32(acc_int.wrapping_sub(*n));
                    }
                }
                Value::Real(r) => {
                    if !is_real {
                        is_real = true;
                        acc_real = (acc_int as f64) - r;
                    } else {
                        acc_real -= r;
                    }
                }
                other => return Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
            }
        }

        if is_real { Ok(Value::Real(acc_real)) } else { Ok(Value::Int(wrap32(acc_int))) }
    });

    env.def_subr("*", |args, _| {
        if args.is_empty() {
            return Ok(Value::Int(0));
        }
        let mut is_real = false;
        let mut prod_int = 1i64;
        let mut prod_real = 1.0f64;

        for arg in args {
            match arg {
                Value::Int(n) => {
                    if is_real {
                        prod_real *= *n as f64;
                    } else {
                        prod_int = wrap32(prod_int.wrapping_mul(*n));
                    }
                }
                Value::Real(r) => {
                    if !is_real {
                        is_real = true;
                        prod_real = (prod_int as f64) * r;
                    } else {
                        prod_real *= r;
                    }
                }
                other => return Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
            }
        }

        if is_real { Ok(Value::Real(prod_real)) } else { Ok(Value::Int(wrap32(prod_int))) }
    });

    env.def_subr("/", |args, _| {
        // No argument gives 0, as for + - and *.
        if args.is_empty() {
            return Ok(Value::Int(0));
        }
        if args.len() == 1 {
            return match &args[0] {
                Value::Int(n) => Ok(Value::Int(wrap32(*n))),
                n @ Value::Real(_) => Ok(n.clone()),
                other => Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
            };
        }

        let mut is_real = false;
        let mut acc_int = match &args[0] {
            Value::Int(n) => wrap32(*n),
            Value::Real(_r) => { is_real = true; 0 },
            other => return Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
        };
        let mut acc_real = match &args[0] {
            Value::Real(r) => *r,
            _ => 0.0,
        };

        for arg in &args[1..] {
            match arg {
                Value::Int(0) => return Err(LispError::DivisionByZero),
                Value::Real(r) if *r == 0.0 => return Err(LispError::DivisionByZero),
                Value::Int(n) => {
                    if is_real {
                        acc_real /= *n as f64;
                    } else {
                        acc_int = wrap32(acc_int.wrapping_div(*n));
                    }
                }
                Value::Real(r) => {
                    if !is_real {
                        is_real = true;
                        acc_real = (acc_int as f64) / r;
                    } else {
                        acc_real /= r;
                    }
                }
                other => return Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
            }
        }

        if is_real { Ok(Value::Real(acc_real)) } else { Ok(Value::Int(wrap32(acc_int))) }
    });

    env.def_subr("1+", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Int(n) => Ok(Value::Int(wrap32(n.wrapping_add(1)))),
            Value::Real(r) => Ok(Value::Real(r + 1.0)),
            other => Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
        }
    });

    env.def_subr("1-", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Int(n) => Ok(Value::Int(wrap32(n.wrapping_sub(1)))),
            Value::Real(r) => Ok(Value::Real(r - 1.0)),
            other => Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
        }
    });

    env.def_subr("ABS", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Int(n) => Ok(Value::Int(wrap32(n.wrapping_abs()))),
            Value::Real(r) => Ok(Value::Real(r.abs())),
            other => Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
        }
    });

    env.def_subr("MAX", |args, _| {
        if args.is_empty() { return Ok(Value::Int(0)); }
        let mut max_val = f64::NEG_INFINITY;
        let mut is_real = false;

        for arg in args {
            match arg {
                Value::Int(n) => { max_val = max_val.max(*n as f64); }
                Value::Real(r) => { is_real = true; max_val = max_val.max(*r); }
                other => return Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
            }
        }
        if is_real { Ok(Value::Real(max_val)) } else { Ok(Value::Int(max_val as i64)) }
    });

    env.def_subr("MIN", |args, _| {
        if args.is_empty() { return Ok(Value::Int(0)); }
        let mut min_val = f64::INFINITY;
        let mut is_real = false;

        for arg in args {
            match arg {
                Value::Int(n) => { min_val = min_val.min(*n as f64); }
                Value::Real(r) => { is_real = true; min_val = min_val.min(*r); }
                other => return Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
            }
        }
        if is_real { Ok(Value::Real(min_val)) } else { Ok(Value::Int(min_val as i64)) }
    });

    // (rem [number number ...]): no argument is 0, one is itself, and more
    // take the remainder of each result by the next number, left to right.
    env.def_subr("REM", |args, _| {
        let Some(first) = args.first() else { return Ok(Value::Int(0)) };
        let mut acc = match first {
            Value::Int(n) => Value::Int(wrap32(*n)),
            Value::Real(r) => Value::Real(*r),
            other => return Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
        };
        for arg in &args[1..] {
            acc = match (&acc, arg) {
                (Value::Int(a), Value::Int(b)) => {
                    if *b == 0 { return Err(LispError::DivisionByZero); }
                    Value::Int(wrap32(a.wrapping_rem(*b)))
                }
                (a, b) => {
                    let af = to_float(a)?;
                    let bf = to_float(b)?;
                    if bf == 0.0 { return Err(LispError::DivisionByZero); }
                    Value::Real(af % bf)
                }
            };
        }
        Ok(acc)
    });

    env.def_subr("SQRT", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        let f = to_float(&args[0])?;
        if f < 0.0 { return Err(LispError::Eval(format!("function undefined for argument: {}", args[0]))); }
        Ok(Value::Real(f.sqrt()))
    });

    env.def_subr("EXPT", |args, _| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        let zero_power = || LispError::Eval("function undefined for 0 in negative power".into());
        match (&args[0], &args[1]) {
            (Value::Int(base), Value::Int(exp)) => {
                if *base == 0 && *exp <= 0 {
                    return Err(zero_power());
                }
                if *exp < 0 {
                    // 1 / base^n in integers.
                    return Ok(Value::Int(match base {
                        1 => 1,
                        -1 => if exp % 2 == 0 { 1 } else { -1 },
                        _ => 0,
                    }));
                }
                Ok(Value::Int(wrap32(base.wrapping_pow(*exp.min(&(u32::MAX as i64)) as u32))))
            }
            (base, exp) => {
                let bf = to_float(base)?;
                let ef = to_float(exp)?;
                if bf == 0.0 && ef < 0.0 {
                    return Err(zero_power());
                }
                if bf < 0.0 && ef.fract() != 0.0 {
                    return Err(LispError::Eval(
                        "x**y is undefined when x is real < 0, and y is not a whole number".into(),
                    ));
                }
                Ok(Value::Real(bf.powf(ef)))
            }
        }
    });

    env.def_subr("SIN", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        Ok(Value::Real(to_float(&args[0])?.sin()))
    });

    env.def_subr("COS", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        Ok(Value::Real(to_float(&args[0])?.cos()))
    });

    env.def_subr("ATAN", |args, _| {
        match args.len() {
            1 => Ok(Value::Real(to_float(&args[0])?.atan())),
            2 => Ok(Value::Real(to_float(&args[0])?.atan2(to_float(&args[1])?))),
            n => Err(LispError::WrongArgCount { expected: "1 or 2", actual: n }),
        }
    });

    env.def_subr("FLOAT", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        Ok(Value::Real(to_float(&args[0])?))
    });

    env.def_subr("FIX", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Int(n) => Ok(Value::Int(*n)),
            Value::Real(r) => {
                let t = r.trunc();
                if t.abs() <= i32::MAX as f64 { Ok(Value::Int(t as i64)) } else { Ok(Value::Real(t)) }
            }
            other => Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
        }
    });

    env.def_subr("LOG", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        let n = to_float(&args[0])?;
        if n <= 0.0 {
            return Err(LispError::Eval(format!("function undefined for argument: {}", args[0])));
        }
        Ok(Value::Real(n.ln()))
    });

    env.def_subr("EXP", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        let n = to_float(&args[0])?;
        Ok(Value::Real(n.exp()))
    });

    env.def_subr("LOGAND", |args, _| {
        if args.is_empty() {
            return Ok(Value::Int(0));
        }
        let mut res = match &args[0] {
            Value::Int(n) => *n,
            other => return Err(LispError::TypeError { expected: "integer", actual: other.to_string() }),
        };
        for arg in &args[1..] {
            match arg {
                Value::Int(n) => res &= *n,
                other => return Err(LispError::TypeError { expected: "integer", actual: other.to_string() }),
            }
        }
        Ok(Value::Int(res))
    });

    env.def_subr("LOGIOR", |args, _| {
        let mut res = 0i64;
        for arg in args {
            match arg {
                Value::Int(n) => res |= *n,
                other => return Err(LispError::TypeError { expected: "integer", actual: other.to_string() }),
            }
        }
        Ok(Value::Int(res))
    });

    env.def_subr("~", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Int(n) => Ok(Value::Int(!*n)),
            other => Err(LispError::TypeError { expected: "integer", actual: other.to_string() }),
        }
    });

    // A logical shift of the 32-bit value; the count wraps at 32. Both
    // arguments are optional: (lsh) is 0 and (lsh n) is n.
    env.def_subr("LSH", |args, _| {
        if args.len() > 2 { return Err(LispError::WrongArgCount { expected: "0 to 2", actual: args.len() }); }
        let int_arg = |i: usize, what: &'static str| match args.get(i) {
            None => Ok(0),
            Some(Value::Int(n)) => Ok(*n),
            Some(other) => Err(LispError::TypeError { expected: what, actual: other.to_string() }),
        };
        let bits = int_arg(0, "integer")? as i32 as u32;
        let shift = int_arg(1, "integer shift count")?;
        let count = (shift.unsigned_abs() % 32) as u32;
        let res = if shift >= 0 { bits << count } else { bits >> count };
        Ok(Value::Int(res as i32 as i64))
    });

    env.def_subr("BOOLE", |args, _| {
        if args.len() < 3 { return Err(LispError::WrongArgCount { expected: "at least 3 (op int1 int2 ...)", actual: args.len() }); }
        let op = match &args[0] {
            Value::Int(n) if (0..=15).contains(n) => *n as u8,
            Value::Int(n) => {
                return Err(LispError::Eval(format!(
                    "bad argument value: boole opcode {n} (expected 0..15)"
                )));
            }
            other => return Err(LispError::TypeError { expected: "integer opcode (0-15)", actual: other.to_string() }),
        };

        let eval_boole_pair = |opcode: u8, a: i64, b: i64| -> i64 {
            match opcode {
                0 => 0,
                1 => a & b,
                2 => a & !b,
                3 => a,
                4 => !a & b,
                5 => b,
                6 => a ^ b,
                7 => a | b,
                8 => !(a | b),
                9 => !(a ^ b),
                10 => !b,
                11 => a | !b,
                12 => !a,
                13 => !a | b,
                14 => !(a & b),
                15 => -1,
                _ => 0,
            }
        };

        let mut acc = match &args[1] {
            Value::Int(n) => *n,
            other => return Err(LispError::TypeError { expected: "integer", actual: other.to_string() }),
        };

        for arg in &args[2..] {
            match arg {
                Value::Int(n) => acc = eval_boole_pair(op, acc, *n),
                other => return Err(LispError::TypeError { expected: "integer", actual: other.to_string() }),
            }
        }
        Ok(Value::Int(acc))
    });

    env.def_subr("GCD", |args, _| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        match (&args[0], &args[1]) {
            (Value::Int(mut a), Value::Int(mut b)) => {
                for n in [a, b] {
                    if n < 0 || (a == 0 && b == 0) {
                        return Err(LispError::Eval(format!("improper argument: {n}")));
                    }
                }
                while b != 0 {
                    let t = b;
                    b = a % b;
                    a = t;
                }
                Ok(Value::Int(a.abs()))
            }
            _ => {
                let bad = if matches!(args[0], Value::Int(_)) { &args[1] } else { &args[0] };
                Err(LispError::TypeError { expected: "integer", actual: bad.to_string() })
            }
        }
    });

    env.def_subr("DISTANCE", |args, _| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        let (p1, p1_3d) = to_point_with_dim(&args[0])?;
        let (p2, p2_3d) = to_point_with_dim(&args[1])?;
        let dx = p2[0] - p1[0];
        let dy = p2[1] - p1[1];
        // A 2D point on either side makes it a 2D distance.
        let dz = if p1_3d && p2_3d { p2[2] - p1[2] } else { 0.0 };
        Ok(Value::Real((dx * dx + dy * dy + dz * dz).sqrt()))
    });

    env.def_subr("ANGLE", |args, _| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        let (p1, _) = to_point_with_dim(&args[0])?;
        let (p2, _) = to_point_with_dim(&args[1])?;
        let dx = p2[0] - p1[0];
        let dy = p2[1] - p1[1];
        let mut a = dy.atan2(dx);
        if a < 0.0 { a += 2.0 * std::f64::consts::PI; }
        Ok(Value::Real(a))
    });

    env.def_subr("POLAR", |args, _| {
        if args.len() != 3 { return Err(LispError::WrongArgCount { expected: "3", actual: args.len() }); }
        let (pt, pt_3d) = to_point_with_dim(&args[0])?;
        let ang = to_float(&args[1])?;
        let dist = to_float(&args[2])?;
        let x = pt[0] + dist * ang.cos();
        let y = pt[1] + dist * ang.sin();
        // A 2D point gives a 2D point.
        if !pt_3d {
            return Ok(Value::cons(Value::Real(x), Value::cons(Value::Real(y), Value::Nil)));
        }
        Ok(Value::cons(
            Value::Real(x),
            Value::cons(Value::Real(y), Value::cons(Value::Real(pt[2]), Value::Nil)),
        ))
    });

    env.def_subr("INTERS", |args, _| {
        if args.len() < 4 || args.len() > 5 {
            return Err(LispError::WrongArgCount { expected: "4 or 5 (pt1 pt2 pt3 pt4 [onseg])", actual: args.len() });
        }
        let (pt1, d1) = to_point_with_dim(&args[0])?;
        let (pt2, d2) = to_point_with_dim(&args[1])?;
        let (pt3, d3) = to_point_with_dim(&args[2])?;
        let (pt4, d4) = to_point_with_dim(&args[3])?;
        let test_on_seg = if args.len() == 5 {
            args[4].is_truthy()
        } else {
            true // OpenCAD LISP default: nil means infinite lines, non-nil or omitted means bounded segments
        };

        // Four 3D points: the lines must meet in space. Any 2D point makes it a 2D test and result.
        if d1 && d2 && d3 && d4 {
            return Ok(inters_3d(pt1, pt2, pt3, pt4, test_on_seg).map_or(Value::Nil, |p| {
                Value::cons(
                    Value::Real(p[0]),
                    Value::cons(Value::Real(p[1]), Value::cons(Value::Real(p[2]), Value::Nil)),
                )
            }));
        }

        // 2D line intersection: line 1 = pt1->pt2, line 2 = pt3->pt4
        let (x1, y1) = (pt1[0], pt1[1]);
        let (x2, y2) = (pt2[0], pt2[1]);
        let (x3, y3) = (pt3[0], pt3[1]);
        let (x4, y4) = (pt4[0], pt4[1]);

        let denom = (x1 - x2) * (y3 - y4) - (y1 - y2) * (x3 - x4);
        if denom.abs() < 1e-12 {
            return Ok(Value::Nil); // Parallel or coincident
        }

        let t = ((x1 - x3) * (y3 - y4) - (y1 - y3) * (x3 - x4)) / denom;
        let u = -((x1 - x2) * (y1 - y3) - (y1 - y2) * (x1 - x3)) / denom;

        if test_on_seg {
            if t < -1e-9 || t > 1.0 + 1e-9 || u < -1e-9 || u > 1.0 + 1e-9 {
                return Ok(Value::Nil);
            }
        }

        let ix = x1 + t * (x2 - x1);
        let iy = y1 + t * (y2 - y1);

        Ok(Value::from_slice(&[Value::Real(ix), Value::Real(iy)]))
    });

    // Pi constant
    env.set_local(crate::ast::Symbol::new("PI"), Value::Real(std::f64::consts::PI));
}

/// Integers are 32-bit: arithmetic wraps around like the reference.
fn wrap32(n: i64) -> i64 {
    n as i32 as i64
}

pub(super) fn to_float(val: &Value) -> Result<f64, LispError> {
    match val {
        Value::Int(n) => Ok(*n as f64),
        Value::Real(r) => Ok(*r),
        other => Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
    }
}

/// Parse a 2D or 3D proper point list directly from cons cells with zero heap allocations.
/// Returns `([x, y, z], is_3d)`.
fn to_point_with_dim(val: &Value) -> Result<([f64; 3], bool), LispError> {
    let Value::Cons(c1) = val else {
        return Err(LispError::TypeError { expected: "2D or 3D point list", actual: val.to_string() });
    };
    let Value::Cons(c2) = &c1.cdr else {
        return Err(LispError::TypeError { expected: "2D or 3D point list", actual: val.to_string() });
    };
    // Verify proper list tail (2D, 3D, or longer proper list)
    let (z_opt, mut tail) = match &c2.cdr {
        Value::Nil => (None, &Value::Nil),
        Value::Cons(c3) => (Some(&c3.car), &c3.cdr),
        _ => return Err(LispError::TypeError { expected: "2D or 3D point list", actual: val.to_string() }),
    };
    while let Value::Cons(c) = tail {
        tail = &c.cdr;
    }
    if !tail.is_nil() {
        return Err(LispError::TypeError { expected: "2D or 3D point list", actual: val.to_string() });
    }
    let x = to_float(&c1.car)?;
    let y = to_float(&c2.car)?;
    match z_opt {
        Some(zv) => Ok(([x, y, to_float(zv)?], true)),
        None => Ok(([x, y, 0.0], false)),
    }
}

/// Where the lines p1-p2 and p3-p4 meet in space, or None when they are parallel or skew
/// (or, with `on_seg`, meet outside either segment).
fn inters_3d(p1: [f64; 3], p2: [f64; 3], p3: [f64; 3], p4: [f64; 3], on_seg: bool) -> Option<[f64; 3]> {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (d1, d2, r) = (sub(p2, p1), sub(p4, p3), sub(p1, p3));
    let (a, b, c) = (dot(d1, d1), dot(d1, d2), dot(d2, d2));
    let (d, e) = (dot(d1, r), dot(d2, r));
    let den = a * c - b * b;
    if den.abs() <= 1e-12 * a * c {
        return None;
    }
    let t = (b * e - c * d) / den;
    let u = (a * e - b * d) / den;
    if on_seg && (t < -1e-9 || t > 1.0 + 1e-9 || u < -1e-9 || u > 1.0 + 1e-9) {
        return None;
    }
    let q1 = [p1[0] + t * d1[0], p1[1] + t * d1[1], p1[2] + t * d1[2]];
    let q2 = [p3[0] + u * d2[0], p3[1] + u * d2[1], p3[2] + u * d2[2]];
    let gap = sub(q1, q2);
    let scale = 1.0 + dot(q1, q1).sqrt();
    if dot(gap, gap).sqrt() > 1e-10 * scale {
        return None;
    }
    Some(q1)
}
